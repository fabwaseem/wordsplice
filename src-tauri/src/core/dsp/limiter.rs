// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Look-ahead limiter that keeps true peaks, not just samples, under a ceiling.
use std::collections::VecDeque;

use super::db_to_gain;

/// Delay between input and output, in frames: 5 ms.
pub const DELAY: usize = 240;
const TAPS: usize = 24;
const RELEASE: f32 = 0.9996; // about 50 ms

/// Finds the peak between samples by filling in three points between each pair.
struct Oversampler {
    fir: [[f32; TAPS]; 3],
    hist: [[f32; TAPS]; 2],
}

impl Oversampler {
    fn new() -> Self {
        let mut fir = [[0.0; TAPS]; 3];
        for (p, row) in fir.iter_mut().enumerate() {
            let frac = (p + 1) as f64 / 4.0;
            let mut sum = 0.0;
            for (i, c) in row.iter_mut().enumerate() {
                let x = i as f64 - (TAPS as f64 / 2.0 - 1.0) - frac;
                let w = 0.5 + 0.5 * (std::f64::consts::PI * x / (TAPS as f64 / 2.0 + 0.5)).cos();
                let px = std::f64::consts::PI * x;
                let v = if px.abs() < 1e-9 { 1.0 } else { px.sin() / px } * w;
                *c = v as f32;
                sum += v;
            }
            for c in row.iter_mut() {
                *c /= sum as f32;
            }
        }
        Self { fir, hist: [[0.0; TAPS]; 2] }
    }

    fn peak(&mut self, frame: [f32; 2]) -> f32 {
        let mut top = 0f32;
        for (h, x) in self.hist.iter_mut().zip(frame) {
            h.copy_within(1.., 0);
            h[TAPS - 1] = x;
            top = top.max(h[TAPS / 2 - 1].abs()).max(h[TAPS / 2].abs());
            for row in &self.fir {
                top = top.max(row.iter().zip(h.iter()).map(|(a, b)| a * b).sum::<f32>().abs());
            }
        }
        top
    }
}

pub struct Limiter {
    ceiling: f32,
    over: Oversampler,
    delay: VecDeque<[f32; 2]>,
    /// Smallest gain needed in the look-ahead window, kept in order.
    lows: VecDeque<(u64, f32)>,
    n: u64,
    held: f32,
    /// Averages the held gain so that it moves without corners.
    box_: VecDeque<f32>,
    box_sum: f64,
}

const WINDOW: u64 = (DELAY - TAPS / 2) as u64 / 2;

impl Limiter {
    pub fn new(ceiling_db: f32) -> Self {
        let w = WINDOW as usize;
        Self {
            // The finder reads up to 0.1 dB low between its points.
            ceiling: db_to_gain(ceiling_db - 0.1),
            over: Oversampler::new(),
            delay: VecDeque::from(vec![[0.0; 2]; DELAY]),
            lows: VecDeque::new(),
            n: 0,
            held: 1.0,
            box_: VecDeque::from(vec![1.0; w]),
            box_sum: w as f64,
        }
    }

    /// Output is `DELAY` frames behind the input. Returns the lowest gain used.
    pub fn run(&mut self, x: &mut [[f32; 2]], gain: f32) -> f32 {
        let mut least = 1f32;
        for f in x {
            let input = [f[0] * gain, f[1] * gain];
            let need = (self.ceiling / self.over.peak(input).max(1e-9)).min(1.0);
            while self.lows.back().is_some_and(|(_, g)| *g >= need) {
                self.lows.pop_back();
            }
            self.lows.push_back((self.n, need));
            while self.lows.front().is_some_and(|(at, _)| at + WINDOW * 2 < self.n) {
                self.lows.pop_front();
            }
            self.n += 1;
            let low = self.lows.front().map_or(1.0, |l| l.1);
            self.held = if low < self.held { low } else { 1.0f32.min(low.min(1.0 - (1.0 - self.held) * RELEASE)) };
            self.box_.push_back(self.held);
            let old = self.box_.pop_front().unwrap_or(1.0);
            self.box_sum += f64::from(self.held) - f64::from(old);
            let g = (self.box_sum / self.box_.len() as f64) as f32;
            least = least.min(g);
            self.delay.push_back(input);
            let out = self.delay.pop_front().unwrap_or_default();
            *f = [out[0] * g, out[1] * g];
        }
        least
    }
}

#[cfg(test)]
mod tests {
    use super::super::loudness::measure;
    use super::*;

    #[test]
    fn holds_the_ceiling_on_awkward_material() {
        let mut seed = 1u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 8_388_608.0 - 1.0
        };
        let mut x: Vec<[f32; 2]> = (0..192_000)
            .map(|i| {
                let burst = if (i / 9600) % 3 == 0 { 1.4 } else { 0.1 };
                let t = i as f32 * std::f32::consts::FRAC_PI_2 + 0.785;
                if i < 96_000 { [noise() * burst, noise() * burst] } else { [t.sin() * burst, (t * 0.73).sin() * burst] }
            })
            .collect();
        let mut l = Limiter::new(-1.0);
        for c in x.chunks_mut(777) {
            l.run(c, 1.6);
        }
        let flat: Vec<f32> = x.into_iter().flatten().collect();
        let tp = measure(&flat, 2).unwrap().true_peak;
        assert!(tp <= -0.95 && tp > -2.0, "{tp}");
    }

    #[test]
    fn quiet_sound_passes_untouched() {
        let mut x: Vec<[f32; 2]> = (0..4800).map(|i| [(i as f32 * 0.05).sin() * 0.3; 2]).collect();
        let before = x.clone();
        Limiter::new(-1.0).run(&mut x, 1.0);
        for i in DELAY..4800 {
            assert!((x[i][0] - before[i - DELAY][0]).abs() < 1e-5);
        }
    }
}
