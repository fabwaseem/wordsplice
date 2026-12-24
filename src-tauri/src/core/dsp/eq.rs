// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Second-order filters from the RBJ audio EQ cookbook.
use std::f64::consts::PI;

use crate::core::audio::RATE;

#[derive(Debug, Clone, Copy)]
pub enum Shape {
    HighPass,
    LowPass,
    Bell,
    LowShelf,
    HighShelf,
}

#[derive(Debug, Clone)]
pub struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    pub fn new(shape: Shape, hz: f64, q: f64, gain_db: f64) -> Self {
        let w = 2.0 * PI * hz / f64::from(RATE);
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q);
        let g = 10f64.powf(gain_db / 40.0);
        let (b, a) = match shape {
            Shape::HighPass => ([(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha]),
            Shape::LowPass => ([(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0], [1.0 + alpha, -2.0 * cos, 1.0 - alpha]),
            Shape::Bell => ([1.0 + alpha * g, -2.0 * cos, 1.0 - alpha * g], [1.0 + alpha / g, -2.0 * cos, 1.0 - alpha / g]),
            Shape::LowShelf | Shape::HighShelf => {
                let s = if matches!(shape, Shape::LowShelf) { 1.0 } else { -1.0 };
                let r = 2.0 * g.sqrt() * alpha;
                (
                    [
                        g * ((g + 1.0) - s * (g - 1.0) * cos + r),
                        s * 2.0 * g * ((g - 1.0) - s * (g + 1.0) * cos),
                        g * ((g + 1.0) - s * (g - 1.0) * cos - r),
                    ],
                    [(g + 1.0) + s * (g - 1.0) * cos + r, -s * 2.0 * ((g - 1.0) + s * (g + 1.0) * cos), (g + 1.0) + s * (g - 1.0) * cos - r],
                )
            }
        };
        Self { b: b.map(|x| x / a[0]), a: [a[1] / a[0], a[2] / a[0]], z: [0.0; 2] }
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        let x = f64::from(x);
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y as f32
    }

    pub fn run(&mut self, x: &mut [f32]) {
        for v in x {
            *v = self.tick(*v);
        }
    }

    /// Gain in decibels at a frequency.
    pub fn response_db(&self, hz: f64) -> f64 {
        let w = 2.0 * PI * hz / f64::from(RATE);
        let mag = |c0: f64, c1: f64, c2: f64| {
            let re = c0 + c1 * w.cos() + c2 * (2.0 * w).cos();
            let im = c1 * w.sin() + c2 * (2.0 * w).sin();
            re.hypot(im)
        };
        20.0 * (mag(self.b[0], self.b[1], self.b[2]) / mag(1.0, self.a[0], self.a[1])).log10()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_do_what_they_say() {
        let near = |a: f64, b: f64| assert!((a - b).abs() < 0.15, "{a} {b}");
        let hp = Biquad::new(Shape::HighPass, 80.0, std::f64::consts::FRAC_1_SQRT_2, 0.0);
        near(hp.response_db(80.0), -3.0);
        near(hp.response_db(40.0), -12.3);
        near(hp.response_db(1000.0), 0.0);
        near(Biquad::new(Shape::LowPass, 5000.0, std::f64::consts::FRAC_1_SQRT_2, 0.0).response_db(5000.0), -3.0);
        near(Biquad::new(Shape::Bell, 300.0, 1.0, -6.0).response_db(300.0), -6.0);
        near(Biquad::new(Shape::LowShelf, 200.0, std::f64::consts::FRAC_1_SQRT_2, 4.0).response_db(20.0), 4.0);
        near(Biquad::new(Shape::LowShelf, 200.0, std::f64::consts::FRAC_1_SQRT_2, 4.0).response_db(5000.0), 0.0);
        let hs = Biquad::new(Shape::HighShelf, 8000.0, std::f64::consts::FRAC_1_SQRT_2, 5.0);
        near(hs.response_db(20_000.0), 5.0);
        near(hs.response_db(200.0), 0.0);
        // The running filter agrees with the formula.
        let mut f = Biquad::new(Shape::Bell, 300.0, 1.0, -6.0);
        let x: Vec<f32> = (0..48_000).map(|i| (2.0 * PI * 300.0 * f64::from(i) / 48_000.0).sin() as f32).collect();
        let peak = x.iter().map(|v| f.tick(*v)).skip(24_000).fold(0f32, |m, v| m.max(v.abs()));
        near(20.0 * f64::from(peak).log10(), -6.0);
    }
}
