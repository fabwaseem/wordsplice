// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Turns an audio or video file into one of our 48 kHz files.
use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use opus_decoder::OpusDecoder;
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use super::RATE;
use super::resample::Resampler;
use super::wav::WavWriter;
use crate::error::{AppError, Result};

pub const EXTENSIONS: &[&str] = &[
    "wav", "mp3", "m4a", "aac", "flac", "ogg", "oga", "mp4", "m4v", "mov", "mkv", "webm", "caf",
    "aif", "aiff", "wma", "wmv", "opus",
];

fn unreadable(detail: &str) -> AppError {
    AppError::new(
        "unsupported_audio",
        format!("Wordsplice could not read the audio in this file ({detail})."),
        "Convert it to MP3, M4A or WAV and import that instead.",
    )
}

pub fn silent() -> AppError {
    AppError::new(
        "no_sound",
        "This file has no sound in it.",
        "Check that it is the right file. Some screen recorders save the audio separately.",
    )
}

/// What to do with the channels of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channels {
    /// One voice, however the file stores it.
    Mono,
    /// Music: two channels, a mono file is copied to both.
    Stereo,
    /// Only the left or right side, for an interview with one person on each.
    Side(usize),
}

/// Writes samples at any rate to a new file. Shared by every decoder.
pub struct Sink<'a> {
    wav: WavWriter,
    want: Channels,
    resamplers: Option<(u32, Vec<Resampler>)>,
    split: Vec<Vec<f32>>,
    out: Vec<Vec<f32>>,
    pcm: Vec<f32>,
    cancel: &'a AtomicBool,
}

impl<'a> Sink<'a> {
    pub fn new(dst: &Path, want: Channels, cancel: &'a AtomicBool) -> Result<Self> {
        let n = if want == Channels::Stereo { 2 } else { 1 };
        Ok(Self {
            wav: WavWriter::create(dst, n as u16)?,
            want,
            resamplers: None,
            split: vec![Vec::new(); n],
            out: vec![Vec::new(); n],
            pcm: Vec::new(),
            cancel,
        })
    }

    pub fn push(&mut self, interleaved: &[f32], channels: usize, rate: u32) -> Result<()> {
        if self.cancel.load(Ordering::SeqCst) {
            return Err(AppError::cancelled());
        }
        if channels == 0 || rate == 0 {
            return Err(unreadable("it has no channels"));
        }
        for s in &mut self.split {
            s.clear();
        }
        let ok = |x: f32| if x.is_finite() { x } else { 0.0 };
        for f in interleaved.chunks_exact(channels) {
            match self.want {
                Channels::Mono => self.split[0].push(ok(f.iter().sum::<f32>() / channels as f32)),
                Channels::Side(i) => self.split[0].push(ok(f[i.min(channels - 1)])),
                Channels::Stereo => {
                    self.split[0].push(ok(f[0]));
                    self.split[1].push(ok(f[1.min(channels - 1)]));
                }
            }
        }
        if self.resamplers.as_ref().is_none_or(|(r, _)| *r != rate) {
            self.drain()?;
            let made = self.split.iter().map(|_| Resampler::new(rate, RATE)).collect();
            self.resamplers = Some((rate, made));
        }
        if let Some((_, r)) = &mut self.resamplers {
            for ((r, i), o) in r.iter_mut().zip(&self.split).zip(&mut self.out) {
                if rate == RATE { o.extend_from_slice(i) } else { r.push(i, 0.0, o) }
            }
        }
        self.write()
    }

    pub fn seconds(&self) -> f64 {
        self.wav.frames() as f64 / f64::from(RATE)
    }

    fn drain(&mut self) -> Result<()> {
        if let Some((rate, r)) = &mut self.resamplers
            && *rate != RATE
        {
            for (r, o) in r.iter_mut().zip(&mut self.out) {
                r.flush(o);
            }
        }
        self.write()
    }

    fn write(&mut self) -> Result<()> {
        self.pcm.clear();
        for i in 0..self.out[0].len() {
            self.pcm.extend(self.out.iter().map(|c| c[i]));
        }
        for o in &mut self.out {
            o.clear();
        }
        self.wav.write(&self.pcm)?;
        Ok(())
    }

    pub fn finish(mut self) -> Result<u64> {
        self.drain()?;
        let n = self.wav.finish()?;
        if n == 0 {
            return Err(silent());
        }
        Ok(n)
    }
}

/// Opus is what phones and chat apps use for voice messages. The reader knows
/// the container but has no decoder for it.
struct Opus {
    decoder: OpusDecoder,
    channels: usize,
    pcm: Vec<f32>,
}

const OPUS_RATE: u32 = 48_000;

impl Opus {
    fn new(p: &AudioCodecParameters) -> Result<Self> {
        let channels = p.channels.as_ref().map_or(2, |c| c.count());
        let decoder = OpusDecoder::new(OPUS_RATE, channels).map_err(|e| unreadable(&e.to_string()))?;
        let pcm = vec![0.0; decoder.max_frame_size_per_channel() * channels];
        Ok(Self { decoder, channels, pcm })
    }

    /// The sound in one packet, or None if the packet is damaged.
    fn decode(&mut self, data: &[u8], trim_start: u64, trim_end: u64) -> Option<&[f32]> {
        let n = self.decoder.decode_float(data, &mut self.pcm, false).ok()?;
        let end = n.saturating_sub(trim_end as usize);
        let start = (trim_start as usize).min(end);
        self.pcm.get(start * self.channels..end * self.channels)
    }
}

enum Decoder {
    Opus(Box<Opus>),
    Other(Box<dyn AudioDecoder>),
}

pub fn decode(src: &Path, dst: &Path, want: Channels, cancel: &AtomicBool, progress: impl FnMut(f32)) -> Result<u64> {
    decode_start(src, dst, want, cancel, f64::INFINITY, progress)
}

/// Decodes no more than about the first `seconds`.
fn decode_start(src: &Path, dst: &Path, want: Channels, cancel: &AtomicBool, seconds: f64, mut progress: impl FnMut(f32)) -> Result<u64> {
    let file = File::open(src)?;
    let mut hint = Hint::new();
    if let Some(ext) = src.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            MediaSourceStream::new(Box::new(file), Default::default()),
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| unreadable(&e.to_string()))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| unreadable("it has no audio track"))?;
    let id = track.id;
    let total = track
        .num_frames
        .zip(track.time_base)
        .map(|(n, tb)| n as f64 * f64::from(tb.numer.get()) / f64::from(tb.denom.get()));
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| unreadable("unknown audio format"))?;
    let mut decoder = if params.codec == CODEC_ID_OPUS {
        Decoder::Opus(Box::new(Opus::new(params)?))
    } else {
        let d = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .map_err(|e| unreadable(&e.to_string()))?;
        Decoder::Other(d)
    };

    let mut sink = Sink::new(dst, want, cancel)?;
    let mut samples: Vec<f32> = Vec::new();
    let mut bad = 0u32;
    while sink.seconds() < seconds {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            // A cut-off download still gives everything up to the break.
            Err(SymError::IoError(_)) => break,
            Err(e) => {
                tracing::warn!(error = %e, "import stopped early");
                break;
            }
        };
        if packet.track_id != id {
            continue;
        }
        let sound = match &mut decoder {
            Decoder::Opus(o) => {
                let channels = o.channels;
                o.decode(&packet.data, packet.trim_start.get(), packet.trim_end.get()).map(|pcm| (pcm, channels, OPUS_RATE))
            }
            Decoder::Other(d) => match d.decode(&packet) {
                Ok(buf) => {
                    let (ch, rate) = (buf.spec().channels().count(), buf.spec().rate());
                    samples.resize(buf.samples_interleaved(), 0.0);
                    buf.copy_to_slice_interleaved(&mut samples);
                    Some((samples.as_slice(), ch, rate))
                }
                Err(SymError::DecodeError(_)) => None,
                Err(e) => return Err(unreadable(&e.to_string())),
            },
        };
        let Some((pcm, channels, rate)) = sound else {
            bad += 1;
            if bad > 1000 {
                return Err(unreadable("too much of it is damaged"));
            }
            continue;
        };
        sink.push(pcm, channels, rate)?;
        if let Some(t) = total.filter(|t| *t > 0.0) {
            progress((sink.seconds() / t).min(1.0) as f32);
        }
    }
    sink.finish()
}

/// Decodes with the built-in decoders, then with the ones in Windows.
pub fn import(src: &Path, dst: &Path, want: Channels, cancel: &AtomicBool, progress: impl FnMut(f32)) -> Result<u64> {
    // Decoders meet files from anywhere. A fault in one must end as a message.
    let decoded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decode(src, dst, want, cancel, progress)))
        .unwrap_or_else(|_| Err(unreadable("its decoder stopped")));
    let _first = match decoded {
        Ok(n) => return Ok(n),
        Err(e) if e.code != "unsupported_audio" => return Err(e),
        Err(e) => e,
    };
    #[cfg(windows)]
    {
        if dst.exists() {
            std::fs::remove_file(dst)?;
        }
        let mut sink = Sink::new(dst, want, cancel)?;
        crate::platform::windows_media::decode(src, &mut sink)?;
        return sink.finish();
    }
    #[allow(unreachable_code)]
    Err(_first)
}

/// How many channels a file has and how different they are, from its first two
/// minutes. An interview with one person on each side is worth splitting.
pub fn sides_differ(src: &Path) -> bool {
    let dir = std::env::temp_dir().join(format!("wordsplice-probe-{}", uuid::Uuid::new_v4()));
    let _ = decode_start(src, &dir, Channels::Stereo, &AtomicBool::new(false), 120.0, |_| {});
    let differ = (|| -> std::io::Result<bool> {
        let mut r = super::wav::WavReader::open(&dir)?;
        let v = r.read_vec(0, (r.len() as usize).min(RATE as usize * 120))?;
        let (mut both, mut diff) = (0f64, 0f64);
        for f in v.as_chunks::<2>().0 {
            both += f64::from(f[0] * f[0] + f[1] * f[1]);
            diff += f64::from((f[0] - f[1]) * (f[0] - f[1]));
        }
        Ok(both > 1e-6 && diff > both * 0.5)
    })()
    .unwrap_or(false);
    let _ = std::fs::remove_file(&dir);
    differ
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cut short, scrambled and lying files must end as a message or as the
    /// sound that is really there, never as a crash.
    #[test]
    fn damaged_files_do_not_crash_the_import() {
        let dir = tempfile::tempdir().unwrap();
        let good = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/sample/tune.flac");
        let whole = std::fs::read(&good).unwrap();
        let mut wav = b"RIFF\xff\xff\xff\xffWAVEfmt \x10\0\0\0\x01\0\x02\0\x80\xbb\0\0\0\xee\x02\0\x04\0\x10\0data\xff\xff\xff\xff".to_vec();
        wav.extend([7u8; 4000]);
        let mut cases: Vec<(String, Vec<u8>)> = vec![
            ("empty.wav".into(), vec![]),
            ("text.mp3".into(), b"not sound at all".repeat(500)),
            ("lies.wav".into(), wav),
            ("short.flac".into(), whole[..whole.len() / 3].to_vec()),
        ];
        let mut seed = 7u64;
        for i in 0..12 {
            let mut b = whole[..whole.len().min(200_000)].to_vec();
            for _ in 0..40 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                let at = (seed >> 33) as usize % b.len();
                b[at] = (seed >> 24) as u8;
            }
            cases.push((format!("scrambled{i}.flac"), b));
        }
        for (name, bytes) in cases {
            let src = dir.path().join(&name);
            std::fs::write(&src, bytes).unwrap();
            let r = decode(&src, &dir.path().join(format!("{name}.out")), Channels::Mono, &AtomicBool::new(false), |_| {});
            if let Ok(frames) = r {
                assert!(frames < 48_000 * 60, "{name} became {frames} frames");
            } else if let Err(e) = r {
                assert!(!e.message.is_empty() && !e.hint.is_empty());
            }
        }
    }
}
