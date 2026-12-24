// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Waveform overviews: the loudest moment in each hundredth of a second.
use std::io;
use std::path::Path;

use super::RATE;
use super::wav::WavReader;

/// Values per second.
pub const PER_SECOND: u32 = 100;
const STEP: usize = (RATE / PER_SECOND) as usize;

/// One byte per slot on a decibel scale: 0 is -60 dB or less, 255 is full scale.
pub fn level(peak: f32) -> u8 {
    let db = 20.0 * peak.max(1e-6).log10();
    ((db + 60.0) / 60.0 * 255.0).clamp(0.0, 255.0) as u8
}

pub fn peaks(path: &Path) -> io::Result<Vec<u8>> {
    let mut r = WavReader::open(path)?;
    let mut out = Vec::with_capacity((r.len() / STEP as u64) as usize + 1);
    let block = STEP * 1000;
    let mut at = 0u64;
    while at < r.len() {
        let n = block.min((r.len() - at) as usize);
        let v = r.read_mono(at as i64, n)?;
        out.extend(v.chunks(STEP).map(|c| level(c.iter().fold(0f32, |m, x| m.max(x.abs())))));
        at += n as u64;
    }
    Ok(out)
}
