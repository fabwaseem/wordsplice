// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Compressor and de-esser for speech.
use super::eq::{Biquad, Shape};
use super::{db_to_gain, gain_to_db};
use crate::core::audio::RATE;

fn coeff(ms: f32) -> f32 {
    (-1.0 / (ms * 0.001 * RATE as f32)).exp()
}

/// Soft-knee compressor with a smoothed level detector.
pub struct Compressor {
    threshold: f32,
    ratio: f32,
    makeup: f32,
    attack: f32,
    release: f32,
    env: f32,
}

const KNEE: f32 = 8.0;

impl Compressor {
    /// `amount` from 0 to 1 goes from barely there to broadcast-tight.
    pub fn new(amount: f32) -> Self {
        let threshold = -16.0 - 12.0 * amount;
        let ratio = 1.5 + 2.5 * amount;
        let mut c = Self { threshold, ratio, makeup: 1.0, attack: coeff(6.0), release: coeff(140.0), env: 0.0 };
        // Speech at -20 dB leaves at about the level it came in.
        c.makeup = db_to_gain(-c.curve(-14.0) * 0.8);
        c
    }

    /// Gain change in decibels at a level.
    fn curve(&self, db: f32) -> f32 {
        let over = db - self.threshold;
        let slope = 1.0 / self.ratio - 1.0;
        if over <= -KNEE / 2.0 {
            0.0
        } else if over >= KNEE / 2.0 {
            slope * over
        } else {
            slope * (over + KNEE / 2.0).powi(2) / (2.0 * KNEE)
        }
    }

    pub fn run(&mut self, x: &mut [f32]) {
        for v in x {
            let level = v.abs();
            let k = if level > self.env { self.attack } else { self.release };
            self.env = level + (self.env - level) * k;
            *v *= db_to_gain(self.curve(gain_to_db(self.env))) * self.makeup;
        }
    }
}

/// Turns down only the hissing band, and only while it stands out.
pub struct DeEsser {
    /// A Linkwitz-Riley pair: the two halves add back up without a dip.
    low: [Biquad; 2],
    high: [Biquad; 2],
    amount: f32,
    band: f32,
    full: f32,
    gain: f32,
}

impl DeEsser {
    pub fn new(amount: f32) -> Self {
        let f = |s| Biquad::new(s, 5200.0, std::f64::consts::FRAC_1_SQRT_2, 0.0);
        Self { low: [f(Shape::LowPass), f(Shape::LowPass)], high: [f(Shape::HighPass), f(Shape::HighPass)], amount, band: 0.0, full: 0.0, gain: 1.0 }
    }

    pub fn run(&mut self, x: &mut [f32]) {
        let (fast, slow, smooth) = (coeff(3.0), coeff(60.0), coeff(2.0));
        for v in x {
            let mid = self.high[0].tick(*v);
            let high = self.high[1].tick(mid);
            let mid = self.low[0].tick(*v);
            let low = self.low[1].tick(mid);
            self.band = high * high + (self.band - high * high) * fast;
            self.full = *v * *v + (self.full - *v * *v) * slow;
            // An "s" is louder in this band than the voice around it.
            let over = 10.0 * ((self.band + 1e-10) / (self.full * 0.10 + 1e-7)).log10();
            let cut = (over.max(0.0) * 0.8 * self.amount).min(12.0 * self.amount);
            let want = db_to_gain(-cut);
            self.gain = want + (self.gain - want) * smooth;
            *v = low + high * self.gain;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn tone(hz: f32, amp: f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| (2.0 * PI * hz * i as f32 / RATE as f32).sin() * amp).collect()
    }
    fn rms_db(x: &[f32]) -> f32 {
        10.0 * (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).log10()
    }

    #[test]
    fn compressor_narrows_the_gap_between_loud_and_quiet() {
        let change = |amp: f32| {
            let mut x = tone(200.0, amp, 48_000);
            let before = rms_db(&x[24_000..]);
            Compressor::new(0.6).run(&mut x);
            rms_db(&x[24_000..]) - before
        };
        let (loud, quiet) = (change(0.7), change(0.03));
        assert!(quiet - loud > 6.0, "loud {loud} quiet {quiet}");
    }

    #[test]
    fn de_esser_leaves_vowels_alone() {
        let mut vowel = tone(400.0, 0.3, 48_000);
        let before = rms_db(&vowel[24_000..]);
        DeEsser::new(1.0).run(&mut vowel);
        assert!((rms_db(&vowel[24_000..]) - before).abs() < 0.2);
        let mut ess = tone(7000.0, 0.3, 48_000);
        let before = rms_db(&ess[24_000..]);
        DeEsser::new(1.0).run(&mut ess);
        assert!(before - rms_db(&ess[24_000..]) > 4.0);
    }
}
