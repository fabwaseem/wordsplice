// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Places captured packets on the recording timeline.
//!
//! Two sound devices never run at exactly the same speed, and loopback capture
//! sends nothing while the computer is quiet. Each packet carries a clock time,
//! so gaps become silence and slow drift is absorbed by the resampler.
use super::RATE;
use super::resample::Resampler;

/// Beyond this the packet is treated as a gap or an overlap, not as drift.
const JUMP: f64 = RATE as f64 * 0.04;
const MAX_TRIM: f64 = 0.004;
const CORRECT_OVER: f64 = RATE as f64 * 2.0;

pub struct Aligner {
    resampler: Resampler,
    in_rate: u32,
    written: u64,
    scratch: Vec<f32>,
}

impl Aligner {
    pub fn new(in_rate: u32) -> Self {
        Self {
            resampler: Resampler::new(in_rate, RATE),
            in_rate,
            written: 0,
            scratch: Vec::new(),
        }
    }

    pub fn written(&self) -> u64 {
        self.written
    }

    /// `at_ns` is the recording time of the first frame.
    pub fn push(&mut self, at_ns: i64, rate: u32, mut frames: &[f32], out: &mut Vec<f32>) {
        if rate != self.in_rate {
            self.flush(out);
            self.resampler = Resampler::new(rate, RATE);
            self.in_rate = rate;
        }
        let want = at_ns as f64 * f64::from(RATE) / 1e9;
        let mut err = want - (self.written as f64 + self.resampler.pending());
        // The first packet has nothing before it to disturb, so it is placed
        // exactly. Easing it in would leave the tracks apart for seconds.
        let first = self.written == 0 && self.resampler.pending() == 0.0;
        if err > JUMP || (first && err > 0.0) {
            self.flush(out);
            self.silence_until(want.round() as u64, out);
            err = 0.0;
        } else if err < -JUMP {
            let skip = (-err * f64::from(rate) / f64::from(RATE)).round() as usize;
            if skip >= frames.len() {
                return;
            }
            frames = &frames[skip..];
            err = 0.0;
        }
        self.scratch.clear();
        let trim = (err / CORRECT_OVER).clamp(-MAX_TRIM, MAX_TRIM);
        self.resampler.push(frames, trim, &mut self.scratch);
        self.written += self.scratch.len() as u64;
        out.extend_from_slice(&self.scratch);
    }

    pub fn flush(&mut self, out: &mut Vec<f32>) {
        self.scratch.clear();
        self.resampler.flush(&mut self.scratch);
        self.written += self.scratch.len() as u64;
        out.extend_from_slice(&self.scratch);
    }

    /// Fills with silence up to a recording position, if it is behind.
    pub fn silence_until(&mut self, sample: u64, out: &mut Vec<f32>) {
        if sample > self.written {
            let n = (sample - self.written) as usize;
            out.resize(out.len() + n, 0.0);
            self.written = sample;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds clicks at exact wall-clock times through a card whose clock is off
    /// by `ppm`, and returns the worst click position error in milliseconds.
    fn worst_click_error(ppm: f64, rate: u32, secs: f64, quiet_gaps: bool) -> f64 {
        let true_rate = f64::from(rate) * (1.0 + ppm * 1e-6);
        let mut a = Aligner::new(rate);
        let (mut out, mut worst, mut base) = (Vec::new(), 0f64, 0u64);
        let packet = rate as usize / 100;
        let total = (secs * true_rate) as usize;
        let mut frame = 0usize;
        let mut jitter = 0u64;
        while frame < total {
            let t = frame as f64 / true_rate;
            // Clicks every 10 s; in between, optionally send nothing at all.
            let near_click = (t % 10.0 - 5.0).abs() < 1.0;
            if !quiet_gaps || near_click {
                let data: Vec<f32> = (0..packet)
                    .map(|i| {
                        let ft = (frame + i) as f64 / true_rate;
                        let d = ft % 10.0 - 5.0;
                        if d.abs() < 0.002 { 0.8 } else { 0.0 }
                    })
                    .collect();
                jitter = jitter.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let j = (jitter >> 44) as f64 / 1_048_576.0 * 0.001;
                a.push(((t + j) * 1e9) as i64, rate, &data, &mut out);
            }
            frame += packet;
            if out.len() > RATE as usize * 60 || frame >= total {
                let keep = if frame >= total { 0 } else { RATE as usize * 2 };
                let n = out.len() - keep;
                let mut i = 0;
                while i < n {
                    if out[i] > 0.4 {
                        let end = (i..out.len()).find(|&k| out[k] < 0.4).unwrap_or(i);
                        let at = (base + (i + end) as u64 / 2) as f64 / f64::from(RATE);
                        let click = ((at - 5.0) / 10.0).round() * 10.0 + 5.0;
                        worst = worst.max((at - click).abs() * 1000.0);
                        i = end + 1;
                    } else {
                        i += 1;
                    }
                }
                out.drain(..n);
                base += n as u64;
            }
        }
        worst
    }

    #[test]
    fn four_hours_of_drift_stays_within_five_ms() {
        std::thread::scope(|s| {
            for (ppm, rate) in [(250.0, 48000), (-250.0, 44100)] {
                s.spawn(move || {
                    let w = worst_click_error(ppm, rate, 4.0 * 3600.0, false);
                    assert!(w < 5.0, "{ppm} ppm: {w} ms");
                });
            }
        });
    }

    #[test]
    fn a_late_first_packet_is_placed_exactly() {
        let mut a = Aligner::new(16000);
        let mut out = Vec::new();
        a.push(25_000_000, 16000, &[0.5; 1600], &mut out);
        a.flush(&mut out);
        let first = out.iter().position(|s| *s > 0.4).unwrap();
        assert!(first.abs_diff(1200) <= 2, "{first}");
    }

    #[test]
    fn quiet_loopback_gaps_become_silence() {
        let w = worst_click_error(100.0, 48000, 1800.0, true);
        assert!(w < 5.0, "{w} ms");
    }

    #[test]
    fn overlap_is_dropped_and_rate_can_change() {
        let mut a = Aligner::new(48000);
        let mut out = Vec::new();
        a.push(0, 48000, &vec![0.1; 48000], &mut out);
        a.push(500_000_000, 48000, &vec![0.1; 48000], &mut out); // half repeats
        a.push(1_500_000_000, 44100, &vec![0.1; 44100], &mut out);
        a.flush(&mut out);
        assert!((out.len() as i64 - 120_000).abs() < 120, "{}", out.len());
        assert_eq!(out.len() as u64, a.written());
    }
}
