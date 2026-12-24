// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Packs short utterances into one model pass.
//!
//! The model always processes a 30 second window, so sending each short reply
//! alone would waste most of the work and hide useful context.
use super::engine::Heard;
use crate::core::audio::vad::Utterance;
use crate::core::audio::SPEECH_RATE as RATE;

fn samples_to_ms(n: u64) -> i64 {
    crate::core::audio::samples_to_ms(n, RATE)
}

const MAX: u64 = RATE as u64 * 28;
const GAP: u64 = RATE as u64 / 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pack {
    pub parts: Vec<Utterance>,
}

impl Pack {
    fn len(&self) -> u64 {
        self.parts.iter().map(|u| u.end - u.start).sum::<u64>()
            + GAP * (self.parts.len() as u64).saturating_sub(1)
    }

    /// Joined audio with a short silence between parts.
    pub fn audio(&self, mut read: impl FnMut(Utterance) -> Vec<f32>) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.len() as usize);
        for (i, u) in self.parts.iter().enumerate() {
            if i > 0 {
                out.resize(out.len() + GAP as usize, 0.0);
            }
            out.extend(read(*u));
        }
        out
    }

    /// Converts a time in the joined audio back to recording time, and says
    /// which part it belongs to.
    pub fn locate(&self, ms: i64) -> (usize, i64) {
        let mut at = 0i64;
        for (i, u) in self.parts.iter().enumerate() {
            let len = samples_to_ms(u.end - u.start);
            let last = i + 1 == self.parts.len();
            if ms < at + len + samples_to_ms(GAP) / 2 || last {
                let inside = (ms - at).clamp(0, len);
                return (i, samples_to_ms(u.start) + inside);
            }
            at += len + samples_to_ms(GAP);
        }
        (0, ms)
    }

    /// Words with times in the recording. A word never runs past the utterance
    /// it began in, or the pause after it would be lost.
    pub fn words(&self, heard: Vec<Heard>) -> Vec<Heard> {
        heard
            .into_iter()
            .map(|h| {
                let (part, start) = self.locate(h.start_ms);
                let (end_part, end) = self.locate(h.end_ms);
                let end = if end_part == part { end } else { samples_to_ms(self.parts[part].end) };
                Heard { start_ms: start, end_ms: end.max(start), ..h }
            })
            .collect()
    }
}

pub fn pack(utterances: &[Utterance]) -> Vec<Pack> {
    let mut out: Vec<Pack> = Vec::new();
    for &u in utterances {
        if let Some(p) = out.last_mut()
            && p.len() + GAP + (u.end - u.start) <= MAX
        {
            p.parts.push(u);
        } else {
            out.push(Pack { parts: vec![u] });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(a: u64, b: u64) -> Utterance {
        let s = u64::from(RATE);
        Utterance { start: a * s, end: b * s }
    }

    #[test]
    fn packs_and_maps_times_back() {
        let p = pack(&[u(10, 14), u(100, 110), u(200, 226), u(300, 301)]);
        assert_eq!(p.iter().map(|p| p.parts.len()).collect::<Vec<_>>(), [2, 2]);
        assert_eq!(p[0].locate(1000), (0, 11_000));
        assert_eq!(p[0].locate(4500), (1, 100_000));
        assert_eq!(p[0].locate(6500), (1, 102_000));
        assert_eq!(p[0].locate(99_000), (1, 110_000));
        let a = p[0].audio(|u| vec![1.0; (u.end - u.start) as usize]);
        assert_eq!(a.len(), 14 * 16000 + 8000);
    }
}
