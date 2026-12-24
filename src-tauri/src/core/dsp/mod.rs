// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Sound processing. Every processor is a plain struct fed with samples.
pub mod chain;
pub mod eq;
pub mod dynamics;
pub mod hush;
pub mod limiter;
pub mod loudness;
pub mod stretch;

pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

pub fn gain_to_db(g: f32) -> f32 {
    20.0 * g.max(1e-9).log10()
}
