// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! What the recorder needs from an operating system's sound input.
use std::sync::Arc;
use std::time::Duration;

use crate::error::Result;

/// A block of mono audio with the clock time of its first frame.
pub struct Packet {
    pub at_ns: i64,
    pub rate: u32,
    pub frames: Vec<f32>,
}

pub trait Capture {
    /// Waits up to `timeout` for audio. Ok(None) means nothing arrived.
    fn read(&mut self, timeout: Duration) -> Result<Option<Packet>>;
}

/// Opens a capture. Called again after a device disappears, on the same thread.
pub trait Source: Send {
    fn open(&mut self) -> Result<Box<dyn Capture>>;
}

/// The clock that packet times are measured on.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;
