// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Plays faster or slower without changing the pitch (WSOLA). For listening
//! only; exports are always at normal speed.
const FRAME: usize = 1440; // 30 ms
const HOP: usize = FRAME / 2;
const SEARCH: usize = 480; // 10 ms

pub struct Stretch {
    speed: f64,
    input: Vec<[f32; 2]>,
    /// Where the next frame is wanted in `input`.
    want: f64,
    /// Where the natural continuation of the last frame is.
    next: usize,
    tail: Vec<[f32; 2]>,
}

impl Stretch {
    pub fn new(speed: f64) -> Self {
        Self { speed, input: Vec::new(), want: 0.0, next: 0, tail: vec![[0.0; 2]; HOP] }
    }

    pub fn push(&mut self, x: &[[f32; 2]], out: &mut Vec<[f32; 2]>) {
        if (self.speed - 1.0).abs() < 0.001 {
            out.extend_from_slice(x);
            return;
        }
        self.input.extend_from_slice(x);
        while self.want as usize + SEARCH * 2 + FRAME < self.input.len() && self.next + HOP < self.input.len() {
            let centre = self.want as usize;
            let best = self.best(centre);
            for i in 0..HOP {
                let f = i as f32 / HOP as f32;
                let g = 0.5 - 0.5 * (f * std::f32::consts::PI).cos();
                let a = self.tail[i];
                let b = self.input[best + i];
                out.push([a[0] * (1.0 - g) + b[0] * g, a[1] * (1.0 - g) + b[1] * g]);
            }
            self.tail.copy_from_slice(&self.input[best + HOP..best + FRAME]);
            self.next = best + HOP;
            self.want += HOP as f64 * self.speed;
            let drop = (self.want as usize).min(self.next).saturating_sub(SEARCH);
            if drop > 48_000 {
                self.input.drain(..drop);
                self.want -= drop as f64;
                self.next -= drop;
            }
        }
    }

    /// The start near `centre` that continues the last frame most smoothly.
    fn best(&self, centre: usize) -> usize {
        let goal = &self.input[self.next..self.next + HOP];
        let from = centre.saturating_sub(SEARCH);
        let score = |at: usize| {
            let (mut dot, mut e) = (0f32, 1e-6f32);
            for i in (0..HOP).step_by(4) {
                let (a, b) = (goal[i][0] + goal[i][1], self.input[at + i][0] + self.input[at + i][1]);
                dot += a * b;
                e += b * b;
            }
            dot / e.sqrt()
        };
        (from..=centre + SEARCH).step_by(6).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(centre)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_changes_and_pitch_does_not() {
        for speed in [0.75, 1.5, 2.0] {
            let x: Vec<[f32; 2]> = (0..192_000).map(|i| [(i as f32 * 0.0262).sin() * 0.5; 2]).collect(); // 200 Hz
            let mut s = Stretch::new(speed);
            let mut out = Vec::new();
            for c in x.chunks(960) {
                s.push(c, &mut out);
            }
            let want = 192_000.0 / speed;
            assert!((out.len() as f64 - want).abs() < 5000.0, "{speed}: {}", out.len());
            let body = &out[9600..out.len() - 4800];
            let turns = body.windows(2).filter(|w| w[0][0] <= 0.0 && w[1][0] > 0.0).count() as f64 / body.len() as f64 * 48_000.0;
            assert!((turns - 200.0).abs() < 4.0, "{speed}: {turns} Hz");
            let jump = body.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0f32, f32::max);
            assert!(jump < 0.03, "{speed}: {jump}");
        }
    }
}
