// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Windowed-sinc resampler with a ratio that can be nudged while running, so a
//! sound card whose clock runs slightly fast or slow stays on the timeline.
use std::f64::consts::PI;

const PHASES: usize = 256;
const ZERO_CROSSINGS: f64 = 16.0;

pub struct Resampler {
    base_step: f64,
    half: usize,
    table: Vec<f32>, // (PHASES + 1) rows of 2 * half taps
    buf: Vec<f32>,
    pos: f64, // next output position, in input samples from buf[0]
}

impl Resampler {
    pub fn new(in_rate: u32, out_rate: u32) -> Self {
        let base_step = f64::from(in_rate) / f64::from(out_rate);
        let cutoff = (1.0 / base_step).min(1.0) * 0.94;
        let half = (ZERO_CROSSINGS / cutoff).ceil() as usize;
        let mut table = Vec::with_capacity((PHASES + 1) * 2 * half);
        for p in 0..=PHASES {
            let frac = p as f64 / PHASES as f64;
            let row: Vec<f64> = (0..2 * half)
                .map(|i| {
                    let x = i as f64 - (half as f64 - 1.0) - frac;
                    let t = x * cutoff;
                    let sinc = if t.abs() < 1e-9 {
                        1.0
                    } else {
                        (PI * t).sin() / (PI * t)
                    };
                    let w = (x / half as f64).clamp(-1.0, 1.0);
                    sinc * (0.42 + 0.5 * (PI * w).cos() + 0.08 * (2.0 * PI * w).cos())
                })
                .collect();
            let sum: f64 = row.iter().sum();
            table.extend(row.iter().map(|v| (v / sum) as f32));
        }
        let mut r = Self {
            base_step,
            half,
            table,
            buf: Vec::new(),
            pos: 0.0,
        };
        r.reset();
        r
    }

    /// Forgets history. The next input sample maps to the next output sample.
    pub fn reset(&mut self) {
        self.buf.clear();
        self.buf.resize(self.half, 0.0);
        self.pos = self.half as f64;
    }

    /// Output samples still owed for input already pushed.
    pub fn pending(&self) -> f64 {
        (self.buf.len() as f64 - self.pos) / self.base_step
    }

    /// `trim` above 0 makes slightly more output, below 0 slightly less.
    pub fn push(&mut self, input: &[f32], trim: f64, out: &mut Vec<f32>) {
        self.buf.extend_from_slice(input);
        self.run(trim, out);
    }

    /// Emits everything still owed, padding with silence, then resets.
    pub fn flush(&mut self, out: &mut Vec<f32>) {
        let want = self.pending().round().max(0.0) as usize;
        let start = out.len();
        self.buf.resize(self.buf.len() + self.half + 1, 0.0);
        self.run(0.0, out);
        out.resize(start + want, 0.0);
        self.reset();
    }

    fn run(&mut self, trim: f64, out: &mut Vec<f32>) {
        let step = self.base_step * (1.0 - trim);
        let taps = 2 * self.half;
        while self.pos as usize + self.half < self.buf.len() {
            let i = self.pos as usize;
            let ph = (self.pos - i as f64) * PHASES as f64;
            let p = ph as usize;
            let f = (ph - p as f64) as f32;
            let a = &self.table[p * taps..(p + 1) * taps];
            let b = &self.table[(p + 1).min(PHASES) * taps..][..taps];
            let x = &self.buf[i + 1 - self.half..][..taps];
            let (mut sa, mut sb) = (0f32, 0f32);
            for k in 0..taps {
                sa += x[k] * a[k];
                sb += x[k] * b[k];
            }
            out.push(sa + (sb - sa) * f);
            self.pos += step;
        }
        let drop = (self.pos as usize).saturating_sub(self.half);
        if drop > 4096 {
            self.buf.drain(..drop);
            self.pos -= drop as f64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f64, secs: f64) -> Vec<f32> {
        (0..(f64::from(rate) * secs) as usize)
            .map(|i| (2.0 * PI * hz * i as f64 / f64::from(rate)).sin() as f32 * 0.5)
            .collect()
    }

    #[test]
    fn keeps_speech_and_length_at_common_rates() {
        for rate in [8000, 16000, 44100, 48000, 96000] {
            let mut r = Resampler::new(rate, 16000);
            let mut out = Vec::new();
            for c in tone(rate, 1000.0, 2.0).chunks(479) {
                r.push(c, 0.0, &mut out);
            }
            r.flush(&mut out);
            assert!((out.len() as i64 - 32000).abs() <= 1, "{rate}: {}", out.len());
            let want = tone(16000, 1000.0, 2.0);
            let err = (4000..28000)
                .map(|i| (out[i] - want[i]).abs())
                .fold(0.0, f32::max);
            assert!(err < 0.01, "{rate}: {err}");
        }
    }

    #[test]
    fn removes_content_that_would_alias() {
        let mut r = Resampler::new(48000, 16000);
        let mut out = Vec::new();
        r.push(&tone(48000, 11_000.0, 1.0), 0.0, &mut out);
        let peak = out[1000..15000].iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!(peak < 0.002, "{peak}");
    }
}
