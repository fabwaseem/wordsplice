// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The voice clean-up chain, applied to a recording before it is cut, so that a
//! cut never changes how the sound around it was treated.
use serde::{Deserialize, Serialize};

use super::dynamics::{Compressor, DeEsser};
use super::eq::{Biquad, Shape};
use super::hush::hush;
use super::{db_to_gain, gain_to_db};
use crate::core::audio::RATE;

/// One voice's settings. Amounts run from 0 (off) to 100.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Clean {
    pub on: bool,
    pub denoise: f32,
    /// Removes rumble below this frequency. 0 is off.
    pub low_cut: f32,
    pub body: f32,
    pub mud: f32,
    pub presence: f32,
    pub air: f32,
    pub compress: f32,
    pub de_ess: f32,
    /// Bring every voice to the same loudness.
    pub match_level: bool,
    /// Follow a speaker who drifts away from the microphone.
    pub ride: f32,
}

impl Default for Clean {
    fn default() -> Self {
        Self { on: true, denoise: 0.0, low_cut: 80.0, body: 0.0, mud: 0.0, presence: 0.0, air: 0.0, compress: 30.0, de_ess: 0.0, match_level: true, ride: 0.0 }
    }
}

impl Clean {
    /// Keeps values that came from a file or the window inside sane limits.
    pub fn tidy(mut self) -> Self {
        let c = |x: f32, lo: f32, hi: f32| if x.is_finite() { x.clamp(lo, hi) } else { lo.max(0.0) };
        self.denoise = c(self.denoise, 0.0, 100.0);
        self.low_cut = c(self.low_cut, 0.0, 200.0);
        self.body = c(self.body, -12.0, 12.0);
        self.mud = c(self.mud, -12.0, 12.0);
        self.presence = c(self.presence, -12.0, 12.0);
        self.air = c(self.air, -12.0, 12.0);
        self.compress = c(self.compress, 0.0, 100.0);
        self.de_ess = c(self.de_ess, 0.0, 100.0);
        self.ride = c(self.ride, 0.0, 100.0);
        self
    }

    pub fn filters(&self) -> Vec<Biquad> {
        let mut f = Vec::new();
        let q = std::f64::consts::FRAC_1_SQRT_2;
        if self.low_cut >= 20.0 {
            let hz = f64::from(self.low_cut);
            f.push(Biquad::new(Shape::HighPass, hz, 0.541, 0.0));
            f.push(Biquad::new(Shape::HighPass, hz, 1.307, 0.0));
        }
        for (shape, hz, q, db) in [
            (Shape::LowShelf, 160.0, q, self.body),
            (Shape::Bell, 350.0, 0.9, self.mud),
            (Shape::Bell, 3500.0, 0.8, self.presence),
            (Shape::HighShelf, 9000.0, q, self.air),
        ] {
            if db.abs() > 0.05 {
                f.push(Biquad::new(shape, hz, q, f64::from(db)));
            }
        }
        f
    }
}

/// How loud a recording's speech is, measured once when it is imported.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// LUFS of the speech. None when there was none.
    pub speech: Option<f32>,
    /// Decibels to add at full riding, one value per half second.
    pub ride: Vec<f32>,
    /// Loudness of the steady noise at each pitch.
    pub noise: Vec<f32>,
}

/// Every voice is brought here before compression.
const VOICE_LEVEL: f32 = -20.0;
const RIDE_STEP: f32 = 0.5;

impl Profile {
    pub fn measure(mono: impl Fn(usize) -> Option<Vec<f32>>) -> Self {
        // Blocks of half a second.
        let mut db = Vec::new();
        let mut meter = super::loudness::Meter::new(1).ok();
        let mut print = super::hush::Print::default();
        let mut i = 0;
        while let Some(b) = mono(i) {
            if b.is_empty() {
                break;
            }
            db.push(10.0 * (b.iter().map(|x| x * x).sum::<f32>() / b.len() as f32).max(1e-10).log10());
            print.push(&b);
            if let Some(m) = &mut meter {
                let _ = m.push(&b);
            }
            i += 1;
        }
        let speech = meter.and_then(|m| m.read().ok()).and_then(|l| l.integrated).map(|x| x as f32).filter(|x| *x > -60.0);
        let top = db.iter().copied().fold(-100.0f32, f32::max);
        let talking: Vec<bool> = db.iter().map(|d| *d > top - 26.0).collect();
        let mean = |from: usize, to: usize| {
            let (mut s, mut n) = (0f32, 0f32);
            for k in from..to.min(db.len()) {
                if talking[k] {
                    s += 10f32.powf(db[k] / 10.0);
                    n += 1.0;
                }
            }
            (n > 0.0).then(|| 10.0 * (s / n).log10())
        };
        let all = mean(0, db.len()).unwrap_or(-30.0);
        let mut last = 0.0;
        let raw: Vec<f32> = (0..db.len())
            .map(|k| {
                // Eight seconds around each moment; silence keeps the last value.
                if let Some(m) = mean(k.saturating_sub(8), k + 9) {
                    last = (all - m).clamp(-8.0, 8.0);
                }
                last
            })
            .collect();
        let ride = (0..raw.len())
            .map(|k| {
                let w = &raw[k.saturating_sub(3)..(k + 4).min(raw.len())];
                w.iter().sum::<f32>() / w.len() as f32
            })
            .collect();
        Self { speech, ride, noise: print.finish() }
    }

    fn ride_db(&self, sample: i64) -> f32 {
        let t = (sample as f64 / f64::from(RATE) / f64::from(RIDE_STEP) - 0.5).max(0.0);
        let i = t as usize;
        let (Some(a), f) = (self.ride.get(i).or(self.ride.last()), (t - i as f64) as f32) else { return 0.0 };
        let b = self.ride.get(i + 1).unwrap_or(a);
        a + (b - a) * f
    }
}

/// Processes one stretch of a recording that starts at `at` samples.
pub fn process(x: &mut [f32], at: i64, c: &Clean, p: &Profile) {
    if !c.on {
        return;
    }
    if c.denoise > 0.0 {
        hush(x, &p.noise, c.denoise / 100.0);
    }
    for f in c.filters().iter_mut().take(if c.low_cut >= 20.0 { 2 } else { 0 }) {
        f.run(x);
    }
    let level = match (c.match_level, p.speech) {
        (true, Some(s)) => (VOICE_LEVEL - s).clamp(-24.0, 24.0),
        _ => 0.0,
    };
    let ride = c.ride / 100.0;
    for (k, block) in x.chunks_mut(48).enumerate() {
        let r = if ride > 0.0 { p.ride_db(at + k as i64 * 48) * ride } else { 0.0 };
        let g = db_to_gain(level + r);
        for v in block {
            *v *= g;
        }
    }
    let skip = if c.low_cut >= 20.0 { 2 } else { 0 };
    for f in c.filters().iter_mut().skip(skip) {
        f.run(x);
    }
    if c.compress > 0.0 {
        // Without level matching the compressor would work on unknown levels.
        let trim = if c.match_level { 0.0 } else { p.speech.map_or(0.0, |s| VOICE_LEVEL - s) };
        let g = db_to_gain(trim);
        x.iter_mut().for_each(|v| *v *= g);
        Compressor::new(c.compress / 100.0).run(x);
        x.iter_mut().for_each(|v| *v /= g);
    }
    if c.de_ess > 0.0 {
        DeEsser::new(c.de_ess / 100.0).run(x);
    }
}

/// The equaliser curve for drawing, in decibels at each frequency.
pub fn curve(c: &Clean, hz: &[f64]) -> Vec<f32> {
    let f = c.filters();
    hz.iter().map(|h| f.iter().map(|b| b.response_db(*h)).sum::<f64>() as f32).collect()
}

pub fn rms_db(x: &[f32]) -> f32 {
    gain_to_db((x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(n: usize, amp: f32) -> Vec<f32> {
        let mut s = 5u32;
        (0..n)
            .map(|_| {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                ((s >> 8) as f32 / 8_388_608.0 - 1.0) * amp
            })
            .collect()
    }

    #[test]
    fn off_means_untouched() {
        let x = noise(10_000, 0.3);
        let mut y = x.clone();
        process(&mut y, 0, &Clean { on: false, denoise: 100.0, ..Clean::default() }, &Profile::default());
        assert_eq!(x, y);
    }

    #[test]
    fn voices_meet_at_one_level() {
        let far: Vec<f32> = noise(48_000 * 4, 0.02);
        let near: Vec<f32> = noise(48_000 * 4, 0.5);
        let out = [far, near].map(|x| {
            let p = Profile::measure(|i| x.chunks(24_000).nth(i).map(<[f32]>::to_vec));
            let mut y = x.clone();
            process(&mut y, 0, &Clean { compress: 0.0, ..Clean::default() }, &p);
            rms_db(&y[24_000..])
        });
        assert!((out[0] - out[1]).abs() < 0.5, "{out:?}");
    }
}
