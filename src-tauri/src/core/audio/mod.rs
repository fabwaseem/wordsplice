// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Reading, writing and measuring audio files.
pub mod align;
pub mod import;
pub mod peaks;
pub mod recorder;
pub mod resample;
pub mod source;
pub mod timeline;
pub mod vad;
pub mod wav;

/// Everything Wordsplice stores, edits and exports is 48 kHz.
pub const RATE: u32 = 48_000;
/// What the speech models listen to.
pub const SPEECH_RATE: u32 = 16_000;

pub fn samples_to_ms(samples: u64, rate: u32) -> i64 {
    (samples * 1000 / u64::from(rate)) as i64
}
