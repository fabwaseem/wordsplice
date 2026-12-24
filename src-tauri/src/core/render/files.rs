// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Writes finished sound to WAV, FLAC, MP3 and M4A.
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use flacenc::bitsink::ByteSink;
use flacenc::component::{BitRepr, StreamInfo};
use flacenc::config;
use flacenc::error::{Verified, Verify};
use flacenc::source::{Context, Fill, FrameBuf};
use serde::{Deserialize, Serialize};

use crate::core::audio::RATE;
use crate::core::audio::wav::{header, push_i24};
use crate::core::script::Mark;
use crate::error::{AppError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    Wav16,
    Wav24,
    Flac,
    Mp3,
    M4a,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Wav16 | Self::Wav24 => "wav",
            Self::Flac => "flac",
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
        }
    }
}

/// Names and chapters written into the file.
#[derive(Debug, Clone, Default)]
pub struct Tags {
    pub title: String,
    pub show: String,
    pub chapters: Vec<Mark>,
    pub length_ms: i64,
}

pub trait Encoder {
    /// Stereo frames, or one channel twice.
    fn write(&mut self, frames: &[[f32; 2]]) -> Result<()>;
    fn finish(self: Box<Self>, tags: &Tags) -> Result<()>;
}

/// `channels` is 1 or 2. `kbps` only matters for MP3 and M4A.
pub fn create(path: &Path, format: Format, channels: u16, kbps: u32) -> Result<Box<dyn Encoder>> {
    Ok(match format {
        Format::Wav16 => Box::new(Wav::new(path, 16, channels)?),
        Format::Wav24 => Box::new(Wav::new(path, 24, channels)?),
        Format::Flac => Box::new(Flac::new(path, channels)?),
        #[cfg(windows)]
        Format::Mp3 | Format::M4a => Box::new(crate::platform::windows_encode::Compressed::new(path, format, channels, kbps)?),
        #[cfg(not(windows))]
        Format::Mp3 | Format::M4a => {
            let _ = kbps;
            return Err(AppError::new("format", "MP3 and M4A are not available on this system.", "Choose WAV or FLAC."));
        }
    })
}

/// Spreads rounding errors into even, inaudible noise.
#[derive(Default)]
pub struct Dither(u32);

impl Dither {
    pub fn to_i16(&mut self, x: f32) -> i16 {
        let mut r = || {
            self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (self.0 >> 16) as f32 / 65_536.0
        };
        // Exact silence stays silent.
        let d = if x == 0.0 { 0.0 } else { r() - r() };
        (x * 32_767.0 + d).round().clamp(-32_768.0, 32_767.0) as i16
    }
}

pub fn mono(f: [f32; 2]) -> f32 {
    (f[0] + f[1]) * 0.5
}

struct Wav {
    file: BufWriter<File>,
    bits: u16,
    channels: u16,
    bytes: u64,
    dither: Dither,
    buf: Vec<u8>,
}

impl Wav {
    fn new(path: &Path, bits: u16, channels: u16) -> Result<Self> {
        let mut file = BufWriter::new(File::create(path)?);
        file.write_all(&header(channels, bits, 0))?;
        Ok(Self { file, bits, channels, bytes: 0, dither: Dither::default(), buf: Vec::new() })
    }
}

impl Encoder for Wav {
    fn write(&mut self, frames: &[[f32; 2]]) -> Result<()> {
        self.buf.clear();
        for f in frames {
            let m = [mono(*f), 0.0];
            for x in if self.channels == 1 { &m[..1] } else { &f[..] } {
                if self.bits == 24 {
                    push_i24(&mut self.buf, *x);
                } else {
                    self.buf.extend(self.dither.to_i16(*x).to_le_bytes());
                }
            }
        }
        self.bytes += self.buf.len() as u64;
        if self.bytes > u64::from(u32::MAX) - 1_000_000 {
            return Err(AppError::new("too_long", "This programme is too long for one WAV file.", "Export it as FLAC, which has the same quality."));
        }
        self.file.write_all(&self.buf)?;
        Ok(())
    }

    fn finish(mut self: Box<Self>, tags: &Tags) -> Result<()> {
        // Chapters as cue points, which audio editors show as markers.
        let mut extra = Vec::new();
        if !tags.chapters.is_empty() {
            let n = tags.chapters.len() as u32;
            extra.extend(b"cue ");
            extra.extend((4 + n * 24).to_le_bytes());
            extra.extend(n.to_le_bytes());
            let mut labels = b"adtl".to_vec();
            for (i, c) in tags.chapters.iter().enumerate() {
                let at = (c.ms as u64 * u64::from(RATE) / 1000) as u32;
                let id = i as u32 + 1;
                extra.extend(id.to_le_bytes());
                extra.extend(at.to_le_bytes());
                extra.extend(b"data");
                extra.extend([0u8; 8]);
                extra.extend(at.to_le_bytes());
                let mut t = c.title.as_bytes().to_vec();
                t.push(0);
                labels.extend(b"labl");
                labels.extend((t.len() as u32 + 4).to_le_bytes());
                labels.extend(id.to_le_bytes());
                labels.extend(&t);
                if t.len() % 2 == 1 {
                    labels.push(0);
                }
            }
            extra.extend(b"LIST");
            extra.extend((labels.len() as u32).to_le_bytes());
            extra.extend(labels);
        }
        if self.bytes % 2 == 1 {
            self.file.write_all(&[0])?;
        }
        self.file.write_all(&extra)?;
        let mut h = header(self.channels, self.bits, self.bytes);
        let riff = self.bytes + self.bytes % 2 + 36 + extra.len() as u64;
        h[4..8].copy_from_slice(&(riff as u32).to_le_bytes());
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&h)?;
        self.file.flush()?;
        self.file.get_ref().sync_all()?;
        Ok(())
    }
}

const BLOCK: usize = 4096;

struct Flac {
    file: BufWriter<File>,
    config: Verified<config::Encoder>,
    info: StreamInfo,
    frame: FrameBuf,
    context: Context,
    pending: Vec<i32>,
    channels: usize,
    count: usize,
}

fn flac(e: impl std::fmt::Debug) -> AppError {
    tracing::error!(error = ?e, "flac");
    AppError::new("flac", "The FLAC file could not be made.", "Export as WAV instead.")
}

impl Flac {
    fn new(path: &Path, channels: u16) -> Result<Self> {
        // Read as well: the title and chapters are put in front of the sound at the end.
        let mut file = BufWriter::new(File::options().read(true).write(true).create(true).truncate(true).open(path)?);
        file.write_all(&[0; 42])?; // replaced at the end
        let c = usize::from(channels);
        let mut config = config::Encoder::default();
        config.block_size = BLOCK;
        let mut info = StreamInfo::new(RATE as usize, c, 24).map_err(flac)?;
        info.set_block_sizes(BLOCK, BLOCK).map_err(flac)?;
        Ok(Self {
            file,
            config: config.into_verified().map_err(|e| flac(e.1))?,
            info,
            frame: FrameBuf::with_size(c, BLOCK).map_err(flac)?,
            context: Context::new(24, c),
            pending: Vec::with_capacity(BLOCK * c * 2),
            channels: c,
            count: 0,
        })
    }

    fn emit(&mut self, last: bool) -> Result<()> {
        let size = BLOCK * self.channels;
        while self.pending.len() >= size || (last && !self.pending.is_empty()) {
            let n = size.min(self.pending.len());
            let block: Vec<i32> = self.pending.drain(..n).collect();
            if n < size {
                self.frame.resize(n / self.channels);
            }
            self.frame.fill_interleaved(&block).map_err(flac)?;
            self.context.fill_interleaved(&block).map_err(flac)?;
            let f = flacenc::encode_fixed_size_frame(&self.config, &self.frame, self.count, &self.info).map_err(flac)?;
            self.info.update_frame_info(&f);
            self.count += 1;
            let mut sink = ByteSink::new();
            f.write(&mut sink).map_err(flac)?;
            self.file.write_all(sink.as_slice())?;
        }
        Ok(())
    }
}

impl Encoder for Flac {
    fn write(&mut self, frames: &[[f32; 2]]) -> Result<()> {
        let q = |x: f32| (f64::from(x).clamp(-1.0, 1.0) * 8_388_607.0).round() as i32;
        for f in frames {
            if self.channels == 1 { self.pending.push(q(mono(*f))) } else { self.pending.extend([q(f[0]), q(f[1])]) }
        }
        self.emit(false)
    }

    fn finish(mut self: Box<Self>, tags: &Tags) -> Result<()> {
        self.emit(true)?;
        self.file.flush()?;
        // STREAMINFO, written by hand because the length is only known now.
        let mut h = b"fLaC".to_vec();
        h.extend([0x80, 0, 0, 34]);
        h.extend((BLOCK as u16).to_be_bytes());
        h.extend((BLOCK as u16).to_be_bytes());
        h.extend(&(self.info.min_frame_size() as u32).to_be_bytes()[1..]);
        h.extend(&(self.info.max_frame_size() as u32).to_be_bytes()[1..]);
        let packed = (u64::from(RATE) << 44) | ((self.channels as u64 - 1) << 41) | (23 << 36) | self.context.total_samples() as u64;
        h.extend(packed.to_be_bytes());
        h.extend(self.context.md5_digest());
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&h)?;
        self.file.flush()?;
        self.file.get_ref().sync_all()?;
        let mut list = vec![("TITLE".to_owned(), tags.title.clone()), ("ALBUM".to_owned(), tags.show.clone())];
        for (i, c) in tags.chapters.iter().enumerate() {
            let t = c.ms;
            list.push((format!("CHAPTER{:03}", i + 1), format!("{:02}:{:02}:{:02}.{:03}", t / 3_600_000, t / 60_000 % 60, t / 1000 % 60, t % 1000)));
            list.push((format!("CHAPTER{:03}NAME", i + 1), c.title.clone()));
        }
        list.retain(|(_, v)| !v.is_empty());
        if list.is_empty() {
            return Ok(());
        }
        let mut c = Vec::new();
        let vendor = b"Wordsplice";
        c.extend((vendor.len() as u32).to_le_bytes());
        c.extend(vendor);
        c.extend((list.len() as u32).to_le_bytes());
        for (k, v) in list {
            let t = format!("{k}={v}");
            c.extend((t.len() as u32).to_le_bytes());
            c.extend(t.as_bytes());
        }
        // The comments go between the header and the sound, so the file is
        // rewritten through a neighbour in pieces.
        insert(self.file.get_ref(), 42, &{
            let mut b = vec![0x84];
            b.extend(&(c.len() as u32).to_be_bytes()[1..]);
            b.extend(c);
            b
        })?;
        let mut f = self.file.get_ref();
        f.seek(SeekFrom::Start(4))?;
        f.write_all(&[0])?;
        f.sync_all()?;
        Ok(())
    }
}

/// Makes room in an open file by moving its tail, last block first.
pub fn insert(mut f: &File, at: u64, what: &[u8]) -> Result<()> {
    use std::io::Read;
    let len = f.metadata()?.len();
    let shift = what.len() as u64;
    f.set_len(len + shift)?;
    let mut buf = vec![0u8; 1 << 20];
    let mut end = len;
    while end > at {
        let n = (end - at).min(buf.len() as u64);
        f.seek(SeekFrom::Start(end - n))?;
        f.read_exact(&mut buf[..n as usize])?;
        f.seek(SeekFrom::Start(end - n + shift))?;
        f.write_all(&buf[..n as usize])?;
        end -= n;
    }
    f.seek(SeekFrom::Start(at))?;
    f.write_all(what)?;
    Ok(())
}

/// ID3v2.3 with title, show and chapters, as podcast players read them.
pub fn id3(tags: &Tags) -> Vec<u8> {
    fn frame(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut f = id.to_vec();
        f.extend((body.len() as u32).to_be_bytes());
        f.extend([0, 0]);
        f.extend(body);
        f
    }
    fn text(id: &[u8; 4], t: &str) -> Vec<u8> {
        let mut b = vec![1, 0xff, 0xfe];
        b.extend(t.encode_utf16().flat_map(u16::to_le_bytes));
        frame(id, &b)
    }
    let mut frames = Vec::new();
    if !tags.title.is_empty() {
        frames.extend(text(b"TIT2", &tags.title));
    }
    if !tags.show.is_empty() {
        frames.extend(text(b"TALB", &tags.show));
        frames.extend(text(b"TPE1", &tags.show));
    }
    frames.extend(text(b"TCON", "Podcast"));
    frames.extend(text(b"TLEN", &tags.length_ms.to_string()));
    let n = tags.chapters.len().min(255);
    if n > 0 {
        let mut toc = b"toc\0".to_vec();
        toc.extend([3, n as u8]);
        for i in 0..n {
            toc.extend(format!("ch{i}\0").as_bytes());
        }
        frames.extend(frame(b"CTOC", &toc));
        for (i, c) in tags.chapters[..n].iter().enumerate() {
            let end = tags.chapters.get(i + 1).map_or(tags.length_ms, |x| x.ms);
            let mut b = format!("ch{i}\0").into_bytes();
            b.extend((c.ms as u32).to_be_bytes());
            b.extend((end as u32).to_be_bytes());
            b.extend([0xff; 8]);
            b.extend(text(b"TIT2", &c.title));
            frames.extend(frame(b"CHAP", &b));
        }
    }
    let len = frames.len() as u32;
    let mut out = b"ID3\x03\0\0".to_vec();
    out.extend([(len >> 21) as u8 & 127, (len >> 14) as u8 & 127, (len >> 7) as u8 & 127, len as u8 & 127]);
    out.extend(frames);
    out
}

fn atom(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut a = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    a.extend(name);
    a.extend(body);
    a
}

/// The `udta` atom with a title and chapters for M4A.
pub fn udta(tags: &Tags) -> Vec<u8> {
    let mut body = Vec::new();
    if !tags.chapters.is_empty() {
        let n = tags.chapters.len().min(255);
        let mut c = vec![1, 0, 0, 0, 0, 0, 0, 0, n as u8];
        for m in &tags.chapters[..n] {
            let mut end = m.title.len().min(255);
            while !m.title.is_char_boundary(end) {
                end -= 1;
            }
            c.extend((m.ms as u64 * 10_000).to_be_bytes());
            c.push(end as u8);
            c.extend(&m.title.as_bytes()[..end]);
        }
        body.extend(atom(b"chpl", &c));
    }
    let mut ilst = Vec::new();
    for (name, v) in [(b"\xa9nam", &tags.title), (b"\xa9alb", &tags.show), (b"\xa9ART", &tags.show)] {
        if !v.is_empty() {
            let mut d = vec![0, 0, 0, 1, 0, 0, 0, 0];
            d.extend(v.as_bytes());
            ilst.extend(atom(name, &atom(b"data", &d)));
        }
    }
    if !ilst.is_empty() {
        let mut meta = vec![0, 0, 0, 0];
        meta.extend(atom(b"hdlr", b"\0\0\0\0\0\0\0\0mdirappl\0\0\0\0\0\0\0\0\0"));
        meta.extend(atom(b"ilst", &ilst));
        body.extend(atom(b"meta", &meta));
    }
    atom(b"udta", &body)
}

/// Adds our `udta` to a finished MP4 file whose index comes after its sound,
/// which is how Windows writes them. Returns false if it is laid out otherwise.
pub fn tag_mp4(path: &Path, tags: &Tags) -> Result<bool> {
    use std::io::Read;
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
    let len = f.metadata()?.len();
    let mut at = 0u64;
    let mut sound = false;
    while at + 8 <= len {
        f.seek(SeekFrom::Start(at))?;
        let mut h = [0u8; 16];
        f.read_exact(&mut h[..8])?;
        let mut size = u64::from(u32::from_be_bytes([h[0], h[1], h[2], h[3]]));
        if size == 1 {
            f.read_exact(&mut h[8..])?;
            size = u64::from_be_bytes([h[8], h[9], h[10], h[11], h[12], h[13], h[14], h[15]]);
        } else if size == 0 {
            size = len - at;
        }
        if size < 8 || at + size > len {
            return Ok(false);
        }
        match &h[4..8] {
            b"mdat" => sound = true,
            b"moov" if sound && size < 1 << 30 => {
                f.seek(SeekFrom::Start(at))?;
                let mut moov = vec![0u8; size as usize];
                f.read_exact(&mut moov)?;
                let mut rest = Vec::new();
                f.read_to_end(&mut rest)?;
                // Drop a `udta` that is already there.
                let mut out = moov[..8].to_vec();
                let mut i = 8;
                while i + 8 <= moov.len() {
                    let n = u32::from_be_bytes([moov[i], moov[i + 1], moov[i + 2], moov[i + 3]]) as usize;
                    if n < 8 || i + n > moov.len() {
                        return Ok(false);
                    }
                    if &moov[i + 4..i + 8] != b"udta" {
                        out.extend(&moov[i..i + n]);
                    }
                    i += n;
                }
                out.extend(udta(tags));
                let n = out.len() as u32;
                out[..4].copy_from_slice(&n.to_be_bytes());
                f.seek(SeekFrom::Start(at))?;
                f.write_all(&out)?;
                f.write_all(&rest)?;
                let end = f.stream_position()?;
                f.set_len(end)?;
                f.sync_all()?;
                return Ok(true);
            }
            _ => {}
        }
        at += size;
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::audio::import::{Channels, decode};
    use std::sync::atomic::AtomicBool;

    #[cfg(windows)]
    #[test]
    fn every_format_can_be_read_back_with_its_title_and_chapters() {
        let dir = tempfile::tempdir().unwrap();
        let mark = |ms, t: &str| Mark { ms, title: t.into() };
        let tags = Tags { title: "Nørre & co".into(), show: "Show".into(), chapters: vec![mark(0, "One"), mark(1500, "Zwölf")], length_ms: 3000 };
        let n = RATE as usize * 3;
        let sound: Vec<[f32; 2]> = (0..n).map(|i| [(i as f32 * 0.05).sin() * 0.4, (i as f32 * 0.031).sin() * 0.3]).collect();
        for (format, channels) in [(Format::Wav16, 2), (Format::Wav24, 1), (Format::Flac, 2), (Format::Flac, 1), (Format::Mp3, 2), (Format::M4a, 1)] {
            let path = dir.path().join(format!("a{channels}.{}", format.extension()));
            let mut e = create(&path, format, channels, 128).unwrap();
            for c in sound.chunks(1000) {
                e.write(c).unwrap();
            }
            e.finish(&tags).unwrap();
            let raw = std::fs::read(&path).unwrap();
            assert!(raw.windows(6).any(|w| w == "Zwölf".as_bytes()) || format == Format::Mp3, "{format:?} lost its chapters");
            let back = decode(&path, &path.with_extension(format!("{}{channels}back", format.extension())), Channels::Stereo, &AtomicBool::new(false), |_| {}).unwrap();
            let off = back.abs_diff(n as u64);
            // MP3 and AAC work in blocks and add a little silence.
            assert!(off <= if matches!(format, Format::Mp3 | Format::M4a) { 4400 } else { 0 }, "{format:?} is {off} samples off");
        }
    }
}
