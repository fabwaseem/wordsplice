// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Hears a whole track, then goes back for anything the model skipped.
//!
//! The speech model sometimes leaves out a sentence altogether. In an editor
//! that would be sound nobody can see, so every voiced stretch that produced no
//! words is played to the model again on its own.
use std::sync::atomic::AtomicBool;

use super::engine::{Engine, Heard, Options};
use super::pack;
use crate::core::audio::vad::{Utterance, level_db};
use crate::core::audio::{SPEECH_RATE as RATE, samples_to_ms};
use crate::error::Result;

const FRAME: usize = RATE as usize / 100; // 10 ms
/// A silence of the transcript this long is suspicious if there is sound in it.
const HOLE_MS: i64 = 700;
const VOICED_MS: usize = 450;

fn at(ms: i64) -> usize {
    (ms.max(0) as usize) * (RATE as usize / 1000)
}

fn floats(audio: &[i16]) -> Vec<f32> {
    audio.iter().map(|x| f32::from(*x) / 32768.0).collect()
}

/// Loudness of each 10 ms of an utterance, and the level that counts as voice.
fn voiced(audio: &[i16]) -> Vec<bool> {
    let db: Vec<f32> = floats(audio).chunks(FRAME).map(level_db).collect();
    let mut sorted = db.clone();
    sorted.sort_by(f32::total_cmp);
    if sorted.is_empty() {
        return Vec::new();
    }
    let low = sorted[sorted.len() / 20];
    let high = sorted[sorted.len() * 19 / 20];
    let line = (low + 8.0).max(high - 26.0);
    db.iter().map(|d| *d > line).collect()
}

/// Stretches of an utterance, in ms of the recording, with voice and no words.
fn holes(audio: &[i16], u: Utterance, words: &[Heard]) -> Vec<(i64, i64)> {
    let (from, to) = (samples_to_ms(u.start, RATE), samples_to_ms(u.end, RATE));
    let end = (u.end as usize).min(audio.len());
    let v = voiced(&audio[(u.start as usize).min(end)..end]);
    let mut edges = vec![from];
    for w in words.iter().filter(|w| w.start_ms >= from && w.start_ms < to) {
        edges.push(w.start_ms);
        edges.push(w.end_ms);
    }
    edges.push(to);
    edges
        .as_chunks::<2>()
        .0
        .iter()
        .filter(|e| e[1] - e[0] >= HOLE_MS)
        .filter(|e| {
            let f = |ms: i64| (((ms - from) / 10).max(0) as usize).min(v.len());
            v[f(e[0])..f(e[1])].iter().filter(|x| **x).count() * 10 >= VOICED_MS
        })
        .map(|e| (e[0], e[1]))
        .collect()
}

/// `audio` is 16 kHz. `progress` runs from 0 to 1.
pub fn listen(engine: &mut Engine, audio: &[i16], spoken: &[Utterance], opt: &Options, cancel: &AtomicBool, mut progress: impl FnMut(f32)) -> Result<Vec<Heard>> {
    let packs = pack::pack(spoken);
    let mut words = Vec::new();
    for (i, p) in packs.iter().enumerate() {
        let sound = p.audio(|u| floats(&audio[u.start as usize..(u.end as usize).min(audio.len())]));
        words.extend(p.words(engine.hear(&sound, opt, cancel)?));
        progress((i + 1) as f32 / packs.len() as f32 * 0.8);
    }
    // Twice at most: a stretch that stays silent is music, a cough or a chair.
    for round in 0..2 {
        let missing: Vec<_> = spoken.iter().flat_map(|u| holes(audio, *u, &words)).collect();
        if missing.is_empty() {
            break;
        }
        for (i, (a, b)) in missing.iter().enumerate() {
            // The first time alone, then without the hint, which can mislead.
            let plain = Options { prompt: if round == 0 { opt.prompt } else { "" }, ..*opt };
            let lead = 60;
            let sound = floats(&audio[at(a - lead).min(audio.len())..at(b + lead).min(audio.len())]);
            let start = (a - lead).max(0);
            words.extend(engine.hear(&sound, &plain, cancel)?.into_iter().filter_map(|w| {
                let w = Heard { start_ms: w.start_ms + start, end_ms: w.end_ms + start, ..w };
                let middle = (w.start_ms + w.end_ms) / 2;
                (middle > *a && middle < *b).then_some(w)
            }));
            progress(0.8 + 0.1 * (round as f32 + (i + 1) as f32 / missing.len() as f32));
        }
        words.sort_by_key(|w| w.start_ms);
    }
    progress(1.0);
    Ok(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_voice_that_has_no_words() {
        // Sound for 5 s with a pause in the middle; words only at the start.
        let mut audio = vec![0i16; 16_000 * 5];
        for (i, x) in audio.iter_mut().enumerate() {
            let loud = !(32_000..40_000).contains(&i);
            *x = ((i as f32 * 0.1).sin() * if loud { 6000.0 } else { 10.0 }) as i16;
        }
        let u = Utterance { start: 0, end: 80_000 };
        let w = |s, e| Heard { text: "a".into(), start_ms: s, end_ms: e, p: 1.0, d: [0.0; 2] };
        assert_eq!(holes(&audio, u, &[w(0, 900), w(1000, 1990)]), [(1990, 5000)]);
        assert!(holes(&audio, u, &[w(0, 1990), w(2500, 4900)]).is_empty());
    }
}
