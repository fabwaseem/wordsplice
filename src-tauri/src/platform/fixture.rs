// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Plays WAV files as if they were live devices, in real time. Used by tests and
//! by debug builds when WORDSPLICE_FIXTURE_DIR is set. Never in release builds.
use std::path::PathBuf;
use std::time::Duration;

use crate::core::audio::source::{Capture, Clock, Packet, Source};
use crate::error::Result;

pub struct FixtureSource {
    pub path: PathBuf,
    pub clock: Clock,
    pub started: Option<i64>,
}

struct FixtureCapture {
    samples: Vec<f32>,
    rate: u32,
    at: usize,
    start: i64,
    clock: Clock,
}

impl Source for FixtureSource {
    fn open(&mut self) -> Result<Box<dyn Capture>> {
        let bytes = std::fs::read(&self.path)?;
        let rate = bytes
            .get(24..28)
            .and_then(|b| b.try_into().ok())
            .map_or(48_000, u32::from_le_bytes);
        let samples = bytes
            .get(44..)
            .unwrap_or_default()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
            .collect();
        let start = *self.started.get_or_insert_with(|| (self.clock)());
        let at = (((self.clock)() - start) as i128 * i128::from(rate) / 1_000_000_000) as usize;
        Ok(Box::new(FixtureCapture { samples, rate, at, start, clock: self.clock.clone() }))
    }
}

impl Capture for FixtureCapture {
    fn read(&mut self, timeout: Duration) -> Result<Option<Packet>> {
        let n = self.rate as usize / 100;
        if self.samples.is_empty() {
            std::thread::sleep(timeout);
            return Ok(None);
        }
        let ns = |frame: usize| self.start + (frame as i128 * 1_000_000_000 / i128::from(self.rate)) as i64;
        let wait = ns(self.at + n) - (self.clock)();
        if wait > 0 {
            std::thread::sleep(Duration::from_nanos(wait as u64));
        }
        // The sound repeats, so a recording can be any length.
        let frames = (0..n).map(|i| self.samples[(self.at + i) % self.samples.len()]).collect();
        let p = Packet { at_ns: ns(self.at), rate: self.rate, frames };
        self.at += n;
        Ok(Some(p))
    }
}
