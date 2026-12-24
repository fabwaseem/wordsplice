// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! 24-bit WAV files at 48 kHz, written so that a crash loses almost nothing.
//!
//! Samples are appended as they arrive. The header is refreshed and the file is
//! flushed every couple of seconds, and readers trust the real file length.
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use super::RATE;

pub const HEADER_LEN: u64 = 44;
const SYNC_EVERY: u64 = RATE as u64 * 2;

pub fn header(channels: u16, bits: u16, data_len: u64) -> [u8; HEADER_LEN as usize] {
    let data = u32::try_from(data_len).unwrap_or(u32::MAX - 36).min(u32::MAX - 36);
    let frame = channels * bits / 8;
    let mut h = [0u8; HEADER_LEN as usize];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(data + 36).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&channels.to_le_bytes());
    h[24..28].copy_from_slice(&RATE.to_le_bytes());
    h[28..32].copy_from_slice(&(RATE * u32::from(frame)).to_le_bytes());
    h[32..34].copy_from_slice(&frame.to_le_bytes());
    h[34..36].copy_from_slice(&bits.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data.to_le_bytes());
    h
}

pub fn push_i24(out: &mut Vec<u8>, x: f32) {
    let v = (f64::from(x).clamp(-1.0, 1.0) * 8_388_607.0).round() as i32;
    out.extend_from_slice(&v.to_le_bytes()[..3]);
}

pub fn read_i24(b: [u8; 3]) -> f32 {
    (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0
}

pub struct WavWriter {
    file: File,
    channels: u16,
    frames: u64,
    synced: u64,
    buf: Vec<u8>,
}

impl WavWriter {
    /// Refuses to replace a file that is already there.
    pub fn create(path: &Path, channels: u16) -> io::Result<Self> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(&header(channels, 24, 0))?;
        Ok(Self { file, channels, frames: 0, synced: 0, buf: Vec::new() })
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    pub fn write(&mut self, interleaved: &[f32]) -> io::Result<()> {
        self.buf.clear();
        for &x in interleaved {
            push_i24(&mut self.buf, x);
        }
        self.file.write_all(&self.buf)?;
        self.frames += (interleaved.len() / usize::from(self.channels)) as u64;
        if self.frames - self.synced >= SYNC_EVERY {
            self.sync()?;
        }
        Ok(())
    }

    pub fn sync(&mut self) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&header(self.channels, 24, self.frames * 3 * u64::from(self.channels)))?;
        self.file.seek(SeekFrom::End(0))?;
        self.file.sync_data()?;
        self.synced = self.frames;
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<u64> {
        self.sync()?;
        Ok(self.frames)
    }
}

/// Repairs the header after a crash. Returns the number of frames kept.
pub fn recover(path: &Path, channels: u16) -> io::Result<u64> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let frame = 3 * u64::from(channels.max(1));
    let frames = file.metadata()?.len().saturating_sub(HEADER_LEN) / frame;
    file.set_len(HEADER_LEN + frames * frame)?;
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&header(channels, 24, frames * frame))?;
    file.sync_all()?;
    Ok(frames)
}

/// Reads any part of one of our own files.
pub struct WavReader {
    file: File,
    channels: usize,
    frames: u64,
    bytes: Vec<u8>,
}

impl WavReader {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let mut h = [0u8; HEADER_LEN as usize];
        file.read_exact(&mut h)?;
        let channels = usize::from(u16::from_le_bytes([h[22], h[23]]));
        let ours = &h[0..4] == b"RIFF" && h[24..28] == RATE.to_le_bytes() && h[34..36] == 24u16.to_le_bytes();
        if !ours || !(1..=2).contains(&channels) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "not a Wordsplice audio file"));
        }
        let frames = (file.metadata()?.len() - HEADER_LEN) / (3 * channels as u64);
        Ok(Self { file, channels, frames, bytes: Vec::new() })
    }

    pub fn len(&self) -> u64 {
        self.frames
    }

    pub fn is_empty(&self) -> bool {
        self.frames == 0
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Fills `out` with interleaved samples from `start`. Before the beginning
    /// and past the end is silence.
    pub fn read(&mut self, start: i64, out: &mut [f32]) -> io::Result<()> {
        out.fill(0.0);
        let want = (out.len() / self.channels) as i64;
        let from = start.clamp(0, self.frames as i64);
        let to = (start + want).clamp(from, self.frames as i64);
        if to == from {
            return Ok(());
        }
        let frame = 3 * self.channels;
        self.file.seek(SeekFrom::Start(HEADER_LEN + from as u64 * frame as u64))?;
        self.bytes.resize((to - from) as usize * frame, 0);
        self.file.read_exact(&mut self.bytes)?;
        let skip = (from - start) as usize * self.channels;
        for (o, b) in out[skip..].iter_mut().zip(self.bytes.as_chunks::<3>().0) {
            *o = read_i24(*b);
        }
        Ok(())
    }

    pub fn read_vec(&mut self, start: i64, frames: usize) -> io::Result<Vec<f32>> {
        let mut v = vec![0.0; frames * self.channels];
        self.read(start, &mut v)?;
        Ok(v)
    }

    /// One channel, or the average of both.
    pub fn read_mono(&mut self, start: i64, frames: usize) -> io::Result<Vec<f32>> {
        let v = self.read_vec(start, frames)?;
        if self.channels == 1 {
            return Ok(v);
        }
        Ok(v.as_chunks::<2>().0.iter().map(|f| (f[0] + f[1]) * 0.5).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_and_reads_back_any_range() {
        let dir = tempfile::tempdir().unwrap();
        for ch in [1u16, 2] {
            let p = dir.path().join(format!("{ch}.wav"));
            let mut w = WavWriter::create(&p, ch).unwrap();
            let data: Vec<f32> = (0..6000).map(|i| ((i * 37) % 2000) as f32 / 1000.0 - 1.0).collect();
            w.write(&data).unwrap();
            assert_eq!(w.finish().unwrap(), 6000 / u64::from(ch));
            let mut r = WavReader::open(&p).unwrap();
            let c = usize::from(ch);
            let got = r.read_vec(-5, 20).unwrap();
            assert!(got[..5 * c].iter().all(|x| *x == 0.0));
            for (a, b) in got[5 * c..].iter().zip(&data) {
                assert!((a - b).abs() < 1e-6);
            }
            let end = r.read_vec(r.len() as i64 - 3, 10).unwrap();
            assert!((end[0] - data[6000 - 3 * c]).abs() < 1e-6 && end[3 * c..].iter().all(|x| *x == 0.0));
        }
        assert!(WavWriter::create(&dir.path().join("1.wav"), 1).is_err(), "never replaces a recording");
    }

    #[test]
    fn recovers_after_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.wav");
        let mut w = WavWriter::create(&p, 1).unwrap();
        w.write(&vec![0.25; 1000]).unwrap();
        drop(w); // the header still says 0
        let mut f = OpenOptions::new().append(true).open(&p).unwrap();
        f.write_all(&[1, 2]).unwrap(); // torn write
        drop(f);
        assert_eq!(recover(&p, 1).unwrap(), 1000);
        let b = std::fs::read(&p).unwrap();
        assert_eq!(b.len(), 44 + 3000);
        assert_eq!(b[40..44], 3000u32.to_le_bytes());
    }
}
