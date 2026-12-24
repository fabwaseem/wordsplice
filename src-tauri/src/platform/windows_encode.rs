// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! MP3, M4A and MP4 through the encoders that are part of Windows, so no
//! encoder with its own licence terms has to be shipped.
use std::path::{Path, PathBuf};

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{GUID, HSTRING, Interface, Result as WinResult};

use crate::core::audio::RATE;
use crate::core::render::files::{Dither, Encoder, Format, Tags, id3, insert, mono, tag_mp4};
use crate::error::{AppError, Result};

fn failed(e: windows::core::Error) -> AppError {
    tracing::error!(error = %e, "media foundation");
    AppError::new(
        "encoder",
        "Windows could not make this kind of file.",
        "Export as WAV or FLAC instead. On an \"N\" edition of Windows, install the Media Feature Pack from Settings, Optional features.",
    )
}

pub fn start() {
    // SAFETY: both calls may be repeated on any thread.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = MFStartup(MF_VERSION, MFSTARTUP_LITE);
    }
}

/// The encoder setting closest to what was asked for.
fn output_type(kind: &GUID, channels: u32, kbps: u32) -> WinResult<IMFMediaType> {
    // SAFETY: plain calls, every object is owned by a smart pointer.
    unsafe {
        let all = MFTranscodeGetAudioOutputAvailableTypes(kind, MFT_ENUM_FLAG_ALL.0 as u32, None)?;
        let mut best: Option<(u32, IMFMediaType)> = None;
        for i in 0..all.GetElementCount()? {
            let t: IMFMediaType = all.GetElement(i)?.cast()?;
            if t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? != channels || t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)? != RATE {
                continue;
            }
            // Raw AAC only; the other payloads are for streaming.
            if t.GetUINT32(&MF_MT_AAC_PAYLOAD_TYPE).unwrap_or(0) != 0 {
                continue;
            }
            let off = t.GetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND)?.abs_diff(kbps * 125);
            if best.as_ref().is_none_or(|b| off < b.0) {
                best = Some((off, t));
            }
        }
        best.map(|b| b.1).ok_or_else(|| MF_E_INVALIDMEDIATYPE.into())
    }
}

fn pcm_type(channels: u32) -> WinResult<IMFMediaType> {
    // SAFETY: as above.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, channels)?;
        t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, channels * 2)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * channels * 2)?;
        t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        Ok(t)
    }
}

fn sample(bytes: &[u8], at: i64, len: i64) -> WinResult<IMFSample> {
    // SAFETY: the buffer is at least as long as `bytes` and stays locked while
    // it is filled.
    unsafe {
        let b = MFCreateMemoryBuffer(bytes.len() as u32)?;
        let mut p = std::ptr::null_mut();
        b.Lock(&mut p, None, None)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        b.Unlock()?;
        b.SetCurrentLength(bytes.len() as u32)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&b)?;
        s.SetSampleTime(at)?;
        s.SetSampleDuration(len)?;
        Ok(s)
    }
}

fn hns(frames: u64) -> i64 {
    (frames as i128 * 10_000_000 / i128::from(RATE)) as i64
}

struct AudioIn {
    stream: u32,
    channels: u16,
    frames: u64,
    dither: Dither,
    bytes: Vec<u8>,
}

impl AudioIn {
    fn write(&mut self, w: &IMFSinkWriter, frames: &[[f32; 2]]) -> WinResult<()> {
        for part in frames.chunks(4800) {
            self.bytes.clear();
            for f in part {
                if self.channels == 1 {
                    self.bytes.extend(self.dither.to_i16(mono(*f)).to_le_bytes());
                } else {
                    self.bytes.extend(self.dither.to_i16(f[0]).to_le_bytes());
                    self.bytes.extend(self.dither.to_i16(f[1]).to_le_bytes());
                }
            }
            let at = hns(self.frames);
            self.frames += part.len() as u64;
            let s = sample(&self.bytes, at, hns(self.frames) - at)?;
            // SAFETY: the writer and sample are valid.
            unsafe { w.WriteSample(self.stream, &s)? };
        }
        Ok(())
    }
}

pub struct Compressed {
    writer: IMFSinkWriter,
    audio: AudioIn,
    path: PathBuf,
    format: Format,
}

impl Compressed {
    /// The file name must end in `.mp3` or `.m4a`; Windows goes by that.
    pub fn new(path: &Path, format: Format, channels: u16, kbps: u32) -> Result<Self> {
        start();
        let kind = if format == Format::Mp3 { MFAudioFormat_MP3 } else { MFAudioFormat_AAC };
        let make = || -> WinResult<(IMFSinkWriter, u32)> {
            // SAFETY: plain calls on objects we own.
            unsafe {
                let w = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, None)?;
                let stream = w.AddStream(&output_type(&kind, u32::from(channels), kbps)?)?;
                w.SetInputMediaType(stream, &pcm_type(u32::from(channels))?, None)?;
                w.BeginWriting()?;
                Ok((w, stream))
            }
        };
        let (writer, stream) = make().map_err(failed)?;
        Ok(Self { writer, audio: AudioIn { stream, channels, frames: 0, dither: Dither::default(), bytes: Vec::new() }, path: path.into(), format })
    }
}

impl Encoder for Compressed {
    fn write(&mut self, frames: &[[f32; 2]]) -> Result<()> {
        self.audio.write(&self.writer, frames).map_err(failed)
    }

    fn finish(self: Box<Self>, tags: &Tags) -> Result<()> {
        // SAFETY: the writer is valid and used only here.
        unsafe { self.writer.Finalize() }.map_err(failed)?;
        drop(self.writer);
        if self.format == Format::Mp3 {
            let f = std::fs::OpenOptions::new().read(true).write(true).open(&self.path)?;
            insert(&f, 0, &id3(tags))?;
            f.sync_all()?;
        } else if !tag_mp4(&self.path, tags)? {
            tracing::warn!("no tags in this M4A file");
        }
        Ok(())
    }
}

/// An MP4 with a picture for every frame and the clip's sound.
pub struct Movie {
    writer: IMFSinkWriter,
    video: u32,
    audio: AudioIn,
    width: usize,
    height: usize,
    fps: u32,
    count: u64,
    nv12: Vec<u8>,
}

impl Movie {
    pub fn new(path: &Path, width: u32, height: u32, fps: u32) -> Result<Self> {
        start();
        let pair = |a: u32, b: u32| (u64::from(a) << 32) | u64::from(b);
        let make = || -> WinResult<(IMFSinkWriter, u32, u32)> {
            // SAFETY: plain calls on objects we own.
            unsafe {
                let w = MFCreateSinkWriterFromURL(&HSTRING::from(path.as_os_str()), None, None)?;
                let common = |t: &IMFMediaType| -> WinResult<()> {
                    t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                    t.SetUINT64(&MF_MT_FRAME_SIZE, pair(width, height))?;
                    t.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
                    t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
                    t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                    t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
                    t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
                    t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
                    t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)
                };
                let out = MFCreateMediaType()?;
                common(&out)?;
                out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
                out.SetUINT32(&MF_MT_AVG_BITRATE, 6_000_000)?;
                out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
                let video = w.AddStream(&out)?;
                let input = MFCreateMediaType()?;
                common(&input)?;
                input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
                input.SetUINT32(&MF_MT_DEFAULT_STRIDE, width)?;
                w.SetInputMediaType(video, &input, None)?;
                let audio = w.AddStream(&output_type(&MFAudioFormat_AAC, 2, 160)?)?;
                w.SetInputMediaType(audio, &pcm_type(2)?, None)?;
                w.BeginWriting()?;
                Ok((w, video, audio))
            }
        };
        let (writer, video, audio) = make().map_err(failed)?;
        Ok(Self {
            writer,
            video,
            audio: AudioIn { stream: audio, channels: 2, frames: 0, dither: Dither::default(), bytes: Vec::new() },
            width: width as usize,
            height: height as usize,
            fps,
            count: 0,
            nv12: vec![0; (width * height * 3 / 2) as usize],
        })
    }

    pub fn sound(&mut self, frames: &[[f32; 2]]) -> Result<()> {
        self.audio.write(&self.writer, frames).map_err(failed)
    }

    /// One picture, four bytes a pixel, red first.
    pub fn picture(&mut self, rgba: &[u8]) -> Result<()> {
        let (w, h) = (self.width, self.height);
        let (y, uv) = self.nv12.split_at_mut(w * h);
        // BT.709, studio range, in 16-bit fixed point.
        for (o, p) in y.iter_mut().zip(rgba.as_chunks::<4>().0) {
            let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
            *o = (16 + ((11_966 * r + 40_254 * g + 4_064 * b + 32_768) >> 16)) as u8;
        }
        for row in 0..h / 2 {
            for col in 0..w / 2 {
                let mut s = [0i32; 3];
                for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    let i = ((row * 2 + dy) * w + col * 2 + dx) * 4;
                    for (c, v) in s.iter_mut().enumerate() {
                        *v += i32::from(rgba[i + c]);
                    }
                }
                let [r, g, b] = s;
                let i = row * w + col * 2;
                uv[i] = (128 + ((-6_596 * r - 22_189 * g + 28_784 * b + 131_072) >> 18)) as u8;
                uv[i + 1] = (128 + ((28_784 * r - 26_145 * g - 2_639 * b + 131_072) >> 18)) as u8;
            }
        }
        let at = (self.count as i64 * 10_000_000) / i64::from(self.fps);
        self.count += 1;
        let end = (self.count as i64 * 10_000_000) / i64::from(self.fps);
        let s = sample(&self.nv12, at, end - at).map_err(failed)?;
        // SAFETY: the writer and sample are valid.
        unsafe { self.writer.WriteSample(self.video, &s) }.map_err(failed)
    }

    pub fn finish(self) -> Result<()> {
        // SAFETY: the writer is valid and used only here.
        unsafe { self.writer.Finalize() }.map_err(failed)
    }
}
