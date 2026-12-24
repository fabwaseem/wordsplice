// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Loudness to ITU-R BS.1770 / EBU R 128, with true peak.
use ebur128::{EbuR128, Mode};
use serde::Serialize;

use crate::core::audio::RATE;
use crate::error::{AppError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loudness {
    /// LUFS over the whole programme. None when there is nothing but silence.
    pub integrated: Option<f64>,
    /// Loudness range in LU.
    pub range: f64,
    /// dBTP, the highest of all channels.
    pub true_peak: f64,
}

pub struct Meter(EbuR128);

fn failed(e: ebur128::Error) -> AppError {
    tracing::error!(error = ?e, "loudness meter");
    AppError::new("loudness", "The loudness could not be measured.", "Try again.")
}

impl Meter {
    pub fn new(channels: u32) -> Result<Self> {
        EbuR128::new(channels, RATE, Mode::I | Mode::LRA | Mode::TRUE_PEAK | Mode::S | Mode::M | Mode::HISTOGRAM)
            .map(Self)
            .map_err(failed)
    }

    pub fn push(&mut self, interleaved: &[f32]) -> Result<()> {
        self.0.add_frames_f32(interleaved).map_err(failed)
    }

    pub fn momentary(&self) -> f64 {
        self.0.loudness_momentary().unwrap_or(f64::NEG_INFINITY)
    }

    pub fn short_term(&self) -> f64 {
        self.0.loudness_shortterm().unwrap_or(f64::NEG_INFINITY)
    }

    pub fn read(&self) -> Result<Loudness> {
        let i = self.0.loudness_global().map_err(failed)?;
        let mut peak = 0f64;
        for c in 0..self.0.channels() {
            peak = peak.max(self.0.true_peak(c).map_err(failed)?);
        }
        Ok(Loudness {
            integrated: i.is_finite().then_some(i),
            range: self.0.loudness_range().unwrap_or(0.0),
            true_peak: 20.0 * peak.max(1e-10).log10(),
        })
    }
}

pub fn measure(interleaved: &[f32], channels: u32) -> Result<Loudness> {
    let mut m = Meter::new(channels)?;
    m.push(interleaved)?;
    m.read()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo(parts: &[(f64, f64)]) -> Vec<f32> {
        let mut out = Vec::new();
        let mut n = 0u32;
        for (secs, dbfs) in parts {
            for _ in 0..(secs * 48_000.0) as usize {
                let v = ((2.0 * std::f64::consts::PI * 1000.0 * f64::from(n) / 48_000.0).sin() * 10f64.powf(dbfs / 20.0)) as f32;
                out.extend([v, v]);
                n += 1;
            }
        }
        out
    }

    /// The published minimum requirement tests of EBU Tech 3341, table 1.
    #[test]
    fn passes_ebu_tech_3341_integrated_tests() {
        let cases: &[(&[(f64, f64)], f64)] = &[
            (&[(20.0, -23.0)], -23.0),
            (&[(20.0, -33.0)], -33.0),
            (&[(10.0, -36.0), (60.0, -23.0), (10.0, -36.0)], -23.0),
            (&[(10.0, -72.0), (10.0, -36.0), (60.0, -23.0), (10.0, -36.0), (10.0, -72.0)], -23.0),
            (&[(20.0, -26.0), (20.1, -20.0), (20.0, -26.0)], -23.0),
        ];
        for (parts, want) in cases {
            let got = measure(&stereo(parts), 2).unwrap().integrated.unwrap();
            assert!((got - want).abs() <= 0.1, "{parts:?}: {got}, wanted {want}");
        }
    }

    /// Tech 3341 test 15 to 18: a tone at a quarter of the sample rate whose
    /// samples miss the real peak. Tolerance +0.2 / -0.4 dB.
    #[test]
    fn finds_peaks_between_samples() {
        for phase in [0.0f64, 45.0, 60.0, 67.5] {
            let x: Vec<f32> = (0..48_000)
                .flat_map(|i| {
                    let fade = (f64::from(i).min(f64::from(48_000 - i)) / 2400.0).min(1.0);
                    let v = 0.5 * fade * (std::f64::consts::FRAC_PI_2 * f64::from(i) + phase.to_radians()).sin();
                    [v as f32, v as f32]
                })
                .collect();
            let tp = measure(&x, 2).unwrap().true_peak;
            assert!((-6.42..=-5.82).contains(&tp), "{phase}: {tp}");
        }
    }

    #[test]
    fn silence_has_no_loudness() {
        assert_eq!(measure(&vec![0.0; 96_000], 2).unwrap().integrated, None);
    }
}
