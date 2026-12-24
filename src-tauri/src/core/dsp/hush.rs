// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Removes steady noise: hiss, hum, fans, a fridge.
//!
//! The noise is measured once over the whole recording, so a moment sounds the
//! same whether it is played, exported or reached by a jump. (RNNoise was tried
//! first. It takes seconds to settle and sometimes takes hiss for a voice.)
use std::sync::Arc;

use realfft::{ComplexToReal, RealFftPlanner, RealToComplex, num_complex::Complex32};

/// 40 ms windows every 10 ms.
const N: usize = 1920;
const HOP: usize = N / 4;
pub const BINS: usize = N / 2 + 1;
/// How far down full strength goes, dB.
const DEEPEST: f32 = 26.0;
/// Levels for the noise print: half decibels from -140 dB up.
const LEVELS: usize = 320;

fn window() -> Vec<f32> {
    (0..N).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos()).collect()
}

/// Finds how loud the steady noise is at every pitch.
pub struct Print {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    count: Vec<u32>,
    seen: u32,
}

impl Default for Print {
    fn default() -> Self {
        Self { fft: RealFftPlanner::new().plan_fft_forward(N), window: window(), count: vec![0; BINS * LEVELS], seen: 0 }
    }
}

impl Print {
    pub fn push(&mut self, x: &[f32]) {
        let (mut b, mut s) = (self.fft.make_input_vec(), self.fft.make_output_vec());
        // A tenth of a second at a time is short enough to fit between words.
        for part in x.as_chunks::<{ HOP * 10 }>().0 {
            if part.iter().all(|v| v.abs() < 1e-5) {
                continue; // digital silence is not the room
            }
            let mut power = vec![0f32; BINS];
            let mut n = 0.0;
            for at in (0..=part.len() - N).step_by(N / 2) {
                for (o, (v, w)) in b.iter_mut().zip(part[at..].iter().zip(&self.window)) {
                    *o = v * w;
                }
                if self.fft.process(&mut b, &mut s).is_ok() {
                    power.iter_mut().zip(&s).for_each(|(p, c)| *p += c.norm_sqr());
                    n += 1.0;
                }
            }
            for (k, p) in power.iter().enumerate() {
                let db = 10.0 * (p / n + 1e-14).log10();
                let level = ((db + 140.0) * 2.0).clamp(0.0, LEVELS as f32 - 1.0) as usize;
                self.count[k * LEVELS + level] += 1;
            }
            self.seen += 1;
        }
    }

    /// Noise power at each pitch in dB, or nothing if there was too little sound.
    pub fn finish(&self) -> Vec<f32> {
        if self.seen < 10 {
            return Vec::new();
        }
        let raw: Vec<f32> = self
            .count
            .chunks(LEVELS)
            .map(|c| {
                let mut left = self.seen / 10 + 1;
                let level = c.iter().position(|n| {
                    left = left.saturating_sub(*n);
                    left == 0
                });
                // The quietest tenth of steady noise sits about 2.5 dB under its mean.
                level.unwrap_or(0) as f32 / 2.0 - 140.0 + 2.5
            })
            .collect();
        (0..BINS)
            .map(|k| {
                let w = &raw[k.saturating_sub(1)..(k + 2).min(BINS)];
                // Hum is narrow, so smoothing must not wash it out.
                let smooth = w.iter().sum::<f32>() / w.len() as f32;
                (smooth.max(raw[k]) * 10.0).round() / 10.0
            })
            .collect()
    }
}

struct Tools {
    there: Arc<dyn RealToComplex<f32>>,
    back: Arc<dyn ComplexToReal<f32>>,
}

/// `noise` comes from [`Print::finish`]; `amount` is 0 to 1.
pub fn hush(x: &mut [f32], noise: &[f32], amount: f32) {
    if noise.len() != BINS || amount <= 0.0 || x.is_empty() {
        return;
    }
    let mut plan = RealFftPlanner::new();
    let t = Tools { there: plan.plan_fft_forward(N), back: plan.plan_fft_inverse(N) };
    let root: Vec<f32> = window().iter().map(|w| w.sqrt()).collect();
    let floor = super::db_to_gain(-DEEPEST * amount.min(1.0));
    // Judged a little louder than it is, so its ripples go too.
    let level: Vec<f32> = noise.iter().map(|d| 10f32.powf((d + 2.5) / 10.0)).collect();
    // The print was taken with a full window, this one is its square root.
    let scale = root.iter().map(|w| w * w).sum::<f32>() / root.iter().map(|w| w.powi(4)).sum::<f32>();
    let dry: Vec<f32> = std::iter::repeat_n(0.0, N).chain(x.iter().copied()).chain(std::iter::repeat_n(0.0, N)).collect();
    let mut wet = vec![0f32; dry.len()];
    let (mut b, mut s) = (t.there.make_input_vec(), t.there.make_output_vec());
    let mut clean = vec![0f32; BINS];
    let mut gain = vec![1f32; BINS];
    for at in (0..=dry.len() - N).step_by(HOP) {
        for (o, (v, w)) in b.iter_mut().zip(dry[at..].iter().zip(&root)) {
            *o = v * w;
        }
        if t.there.process(&mut b, &mut s).is_err() {
            return;
        }
        for k in 0..BINS {
            let post = s[k].norm_sqr() / (level[k] * scale);
            let prior = 0.94 * clean[k] + 0.06 * (post - 1.0).max(0.0);
            gain[k] = (prior / (1.0 + prior)).max(floor);
            clean[k] = gain[k] * gain[k] * post;
        }
        for k in 0..BINS {
            let g = (gain[k.saturating_sub(1)] + 2.0 * gain[k] + gain[(k + 1).min(BINS - 1)]) / 4.0;
            s[k] *= g;
        }
        s[0] = Complex32::new(s[0].re, 0.0);
        s[BINS - 1] = Complex32::new(s[BINS - 1].re, 0.0);
        if t.back.process(&mut s, &mut b).is_err() {
            return;
        }
        for (o, (v, w)) in wet[at..].iter_mut().zip(b.iter().zip(&root)) {
            *o += v * w;
        }
    }
    // Four overlapping squared windows add up to two.
    let norm = 1.0 / (2.0 * N as f32);
    x.iter_mut().zip(&wet[N..]).for_each(|(o, v)| *o = v * norm);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::dsp::chain::rms_db;

    fn hiss(n: usize, amp: f32) -> Vec<f32> {
        let mut s = 7u32;
        (0..n)
            .map(|i| {
                s ^= s << 13;
                s ^= s >> 17;
                s ^= s << 5;
                (s as f32 / 2_147_483_648.0 - 1.0) * amp + 0.004 * (i as f32 * 60.0 * std::f32::consts::TAU / 48_000.0).sin()
            })
            .collect()
    }
    fn voice(n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| {
                let t = i as f32 / 48_000.0;
                let on = if t % 1.0 < 0.7 { 1.0 } else { 0.0 };
                (1..14).map(|h| (std::f32::consts::TAU * 140.0 * h as f32 * t).sin() / h as f32).sum::<f32>() * 0.1 * on
            })
            .collect()
    }

    #[test]
    fn hiss_and_hum_go_and_the_voice_stays() {
        let (v, n) = (voice(480_000), hiss(480_000, 0.01));
        let mut x: Vec<f32> = v.iter().zip(&n).map(|(a, b)| a + b).collect();
        let mut p = Print::default();
        x.chunks(24_000).for_each(|c| p.push(c));
        hush(&mut x, &p.finish(), 1.0);
        let pause = 48_000 * 5 + 36_000..48_000 * 6 - 2400;
        let less = rms_db(&n[pause.clone()]) - rms_db(&x[pause]);
        assert!(less > 18.0, "only {less} dB");
        let talk = 48_000 * 5 + 4800..48_000 * 5 + 28_000;
        let off: Vec<f32> = v[talk.clone()].iter().zip(&x[talk.clone()]).map(|(a, b)| a - b).collect();
        // The error left in speech is well below the speech, and below the noise.
        assert!(rms_db(&v[talk]) - rms_db(&off) > 22.0, "{}", rms_db(&off));
    }

    #[test]
    fn a_quiet_recording_is_not_harmed() {
        // Not even a good room is perfectly silent between words.
        let v: Vec<f32> = voice(480_000).iter().zip(hiss(480_000, 0.0001)).map(|(a, b)| a + b * 0.01).collect();
        let mut p = Print::default();
        v.chunks(24_000).for_each(|c| p.push(c));
        let mut x = v.clone();
        hush(&mut x, &p.finish(), 1.0);
        let off: Vec<f32> = v.iter().zip(&x).map(|(a, b)| a - b).collect();
        assert!(rms_db(&v) - rms_db(&off) > 30.0, "{}", rms_db(&off));
    }
}
