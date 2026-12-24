// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Decodes files that the built-in decoders cannot, using the codecs that ship
//! with Windows (WMA, WMV, Opus and others).
use std::path::Path;

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{HSTRING, Result as WinResult};

use crate::core::audio::import::{Sink, silent};
use crate::error::{AppError, Result};

const FIRST_AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

fn open(src: &Path) -> WinResult<(IMFSourceReader, usize, u32)> {
    // SAFETY: plain Media Foundation calls on this thread; every object is owned
    // by a smart pointer.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(src.as_os_str()), None)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(FIRST_AUDIO, true)?;
        let want = MFCreateMediaType()?;
        want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        want.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        reader.SetCurrentMediaType(FIRST_AUDIO, None, &want)?;
        let got = reader.GetCurrentMediaType(FIRST_AUDIO)?;
        let channels = got.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize;
        let rate = got.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
        Ok((reader, channels, rate))
    }
}

pub fn decode(src: &Path, sink: &mut Sink) -> Result<()> {
    let fail = |e: windows::core::Error| {
        tracing::warn!(error = %e, "media foundation");
        if e.code() == MF_E_INVALIDSTREAMNUMBER {
            return silent();
        }
        AppError::new(
            "unsupported_audio",
            "Wordsplice could not read the audio in this file.",
            "Convert it to MP3, M4A or WAV and import that instead.",
        )
    };
    let (reader, channels, rate) = open(src).map_err(fail)?;
    let mut floats: Vec<f32> = Vec::new();
    loop {
        let mut flags = 0u32;
        let mut sample = None;
        // SAFETY: out-pointers are valid for the call.
        unsafe { reader.ReadSample(FIRST_AUDIO, 0, None, Some(&mut flags), None, Some(&mut sample)) }
            .map_err(fail)?;
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Ok(());
        }
        let Some(sample) = sample else { continue };
        // SAFETY: the buffer stays locked while its bytes are copied out.
        unsafe {
            let buf = sample.ConvertToContiguousBuffer().map_err(fail)?;
            let (mut ptr, mut len) = (std::ptr::null_mut(), 0);
            buf.Lock(&mut ptr, None, Some(&mut len)).map_err(fail)?;
            floats.clear();
            floats.extend(
                std::slice::from_raw_parts(ptr, len as usize)
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes(*b)),
            );
            buf.Unlock().map_err(fail)?;
        }
        sink.push(&floats, channels, rate)?;
    }
}
