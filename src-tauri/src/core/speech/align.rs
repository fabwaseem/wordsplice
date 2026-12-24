// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Places the edges of every word on the sound itself.
//!
//! The speech model says what was said and roughly when: its word times are
//! often a tenth of a second out, enough to leave half a syllable behind a cut.
//! Here a very small sound classifier (`sounds.bin`, trained by
//! scripts/train-sounds.py on generated speech) names the kind of sound in
//! every 10 ms, each spelling is turned into the sounds it can stand for, and
//! the best path through both gives the edges.
use std::sync::OnceLock;

use realfft::RealFftPlanner;

use super::engine::Heard;
use super::spell::{Unit, units};
use crate::core::audio::SPEECH_RATE as RATE;
use crate::core::edit::doc::Word;

const HOP: usize = RATE as usize / 100;
const WIN: usize = 400;
const FFT: usize = 512;
const BANDS: usize = 24;
const CONTEXT: usize = 7;
const FRAME_MS: i64 = 10;

// Tuned by scripts/align-lab.py.
const PRIOR: f32 = 1.11;
const FLOOR: f32 = -3.22;
const SOFT: f32 = 1.03;
const HARD: f32 = 4.73;
const SIGMA_MS: f32 = 52.0;
const CAP: f32 = 18.0;
const UP: f32 = 1.51;
const DOWN: f32 = 3.45;
/// A word is never moved further than this from where it was heard.
const FAR_MS: i64 = 600;

/// Neighbouring frames say much the same, so their evidence is not added up in full.
const WARM: f32 = 0.3;
const NEAR: usize = 3;
const RHYTHM: f32 = 2.0;

struct Net {
    size: [usize; 4],
    prior: Vec<f32>,
    /// Weights and offsets of three layers.
    layers: [(Vec<f32>, Vec<f32>); 3],
}

fn net() -> &'static Net {
    static NET: OnceLock<Net> = OnceLock::new();
    NET.get_or_init(|| {
        let raw = include_bytes!("sounds.bin");
        let word = |i: usize| [raw[i * 4], raw[i * 4 + 1], raw[i * 4 + 2], raw[i * 4 + 3]];
        let size = [0, 1, 2, 3].map(|i| u32::from_le_bytes(word(i)) as usize);
        let mut at = 4;
        let mut take = |n: usize| {
            let v = (at..at + n).map(|i| f32::from_le_bytes(word(i))).collect::<Vec<_>>();
            at += n;
            v
        };
        let prior = take(size[3]);
        let layers = [0, 1, 2].map(|i| (take(size[i] * size[i + 1]), take(size[i + 1])));
        Net { size, prior, layers }
    })
}

/// Triangular bands, as first bin and weights.
fn bank() -> Vec<(usize, Vec<f32>)> {
    let mel = |f: f64| 1127.0 * (1.0 + f / 700.0).ln();
    let hz = |m: f64| 700.0 * ((m / 1127.0).exp() - 1.0);
    let edge = |i: usize| hz(mel(80.0) + (mel(7600.0) - mel(80.0)) * i as f64 / (BANDS + 1) as f64);
    (0..BANDS)
        .map(|b| {
            let (lo, mid, hi) = (edge(b), edge(b + 1), edge(b + 2));
            let w: Vec<f32> = (0..=FFT / 2)
                .map(|k| {
                    let f = k as f64 * f64::from(RATE) / FFT as f64;
                    ((f - lo) / (mid - lo)).min((hi - f) / (hi - mid)).max(0.0) as f32
                })
                .collect();
            let first = w.iter().position(|x| *x > 0.0).unwrap_or(0);
            let last = w.iter().rposition(|x| *x > 0.0).unwrap_or(first);
            (first, w[first..=last].to_vec())
        })
        .collect()
}

/// Log energy in each band; frame `t` is centred on `t` × 10 ms.
fn features(audio: &[i16]) -> Vec<[f32; BANDS]> {
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(FFT);
    let window: Vec<f32> = (0..WIN).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WIN as f32).cos()).collect();
    let bank = bank();
    let (mut buf, mut out) = (fft.make_input_vec(), fft.make_output_vec());
    let mut scratch = fft.make_scratch_vec();
    (0..=audio.len() / HOP)
        .map(|t| {
            buf.fill(0.0);
            for (i, w) in window.iter().enumerate() {
                let at = (t * HOP + i).checked_sub(WIN / 2);
                buf[i] = at.and_then(|a| audio.get(a)).map_or(0.0, |x| f32::from(*x) / 32768.0) * w;
            }
            // The buffers always have the right length, so this cannot fail.
            if fft.process_with_scratch(&mut buf, &mut out, &mut scratch).is_err() {
                return [0.0; BANDS];
            }
            let mut f = [0.0; BANDS];
            for (v, (first, w)) in f.iter_mut().zip(&bank) {
                *v = (w.iter().zip(&out[*first..]).map(|(w, c)| w * c.norm_sqr()).sum::<f32>() + 1e-6).ln();
            }
            f
        })
        .collect()
}

fn percentile(v: &[f32], p: f32) -> f32 {
    let mut s = v.to_vec();
    s.sort_by(f32::total_cmp);
    s.get(((s.len().saturating_sub(1)) as f32 * p).round() as usize).copied().unwrap_or(0.0)
}

fn mean(f: &[f32; BANDS]) -> f32 {
    f.iter().sum::<f32>() / BANDS as f32
}

/// How strongly each frame sounds like each class, with common ones held back.
fn evidence(f: &[[f32; BANDS]], top: f32) -> Vec<Vec<f32>> {
    let net = net();
    let last = f.len().saturating_sub(1);
    let mut x = vec![0.0; net.size[0]];
    (0..f.len())
        .map(|t| {
            for c in 0..=2 * CONTEXT {
                let from = &f[(t + c).saturating_sub(CONTEXT).min(last)];
                for (o, v) in x[c * BANDS..].iter_mut().zip(from) {
                    *o = (v - top) / 4.0;
                }
            }
            let mut h = x.clone();
            for (i, (w, b)) in net.layers.iter().enumerate() {
                let mut y = b.clone();
                for (j, v) in h.iter().enumerate().filter(|(_, v)| **v != 0.0) {
                    for (o, w) in y.iter_mut().zip(&w[j * b.len()..]) {
                        *o += v * w;
                    }
                }
                if i < 2 {
                    y.iter_mut().for_each(|v| *v = v.max(0.0));
                }
                h = y;
            }
            let max = h.iter().copied().fold(f32::MIN, f32::max);
            let sum = h.iter().map(|v| (v - max).exp()).sum::<f32>().ln() + max;
            h.iter().zip(&net.prior).map(|(v, p)| v - sum - p * PRIOR).collect()
        })
        .collect()
}

struct State {
    unit: Unit,
    /// None for the quiet between two words.
    word: Option<usize>,
}

/// Word edges in ms from the start of `f`, for words in order.
fn path(ev: &[Vec<f32>], words: &[(&str, i64)]) -> Vec<Option<(i64, i64)>> {
    let quiet = || State { unit: Unit { sounds: 1, silent: true }, word: None };
    let mut states = vec![quiet()];
    for (i, (t, _)) in words.iter().enumerate() {
        states.extend(units(t).into_iter().map(|unit| State { unit, word: Some(i) }));
        states.push(quiet());
    }
    let (n, m) = (ev.len(), states.len());
    let skip: Vec<f32> = states.iter().map(|s| if s.word.is_none() { 0.0 } else if s.unit.silent { SOFT } else { HARD }).collect();
    let mut best = vec![-1e9f32; m];
    best[0] = 0.0;
    best[1.min(m - 1)] = 0.0;
    let mut back = vec![0u8; n * m];
    let mut next = best.clone();
    for (t, e) in ev.iter().enumerate() {
        for (j, s) in states.iter().enumerate() {
            let mut top = (best[j], 0u8);
            let mut enter = 0.0;
            if let Some(w) = s.word {
                let off = t as i64 * FRAME_MS - words[w].1;
                enter = if off.abs() > FAR_MS { -60.0 } else { -(0.5 * (off as f32 / SIGMA_MS).powi(2)).min(CAP) };
            }
            let mut cost = 0.0;
            for d in 1..=4.min(j) {
                if d > 1 {
                    cost += skip[j - d + 1];
                }
                let fresh = s.word.is_some() && states[j - d].word != s.word;
                let v = best[j - d] - cost + if fresh { enter } else { 0.0 };
                if v > top.0 {
                    top = (v, d as u8);
                }
            }
            let heard = (0..32).filter(|c| s.unit.sounds >> c & 1 == 1).filter_map(|c| e.get(c)).copied().fold(f32::MIN, f32::max);
            next[j] = top.0 + heard.max(FLOOR);
            back[t * m + j] = top.1;
        }
        std::mem::swap(&mut best, &mut next);
    }
    let mut out = vec![None; words.len()];
    let mut j = if m > 1 && best[m - 2] > best[m - 1] { m - 2 } else { m - 1 };
    for t in (0..n).rev() {
        if let Some(w) = states[j].word {
            let at = t as i64 * FRAME_MS;
            let end = out[w].map_or(at + 5, |(_, e)| e);
            out[w] = Some(((at - 5).max(0), end));
        }
        j -= usize::from(back[t * m + j]);
    }
    out
}

/// How long a word usually takes, in no particular unit.
fn usual(t: &str) -> f32 {
    const VOWELS: u32 = 0b111_1110;
    let u: f32 = units(t).iter().map(|u| if u.silent { 0.25 } else if u.sounds & VOWELS != 0 { 1.3 } else { 0.9 }).sum();
    0.6 + u
}

/// Where two words touch, weighs the sound against how long each would then
/// be: nobody says "old" in 60 ms and stretches "radios" over a second.
/// Returns how strange the lengths around each word's start still are.
fn rhythm(words: &[(&str, i64)], found: &mut [Option<(i64, i64)>], start: &[Vec<f32>]) -> Vec<f32> {
    let mut strange = vec![0.0; words.len()];
    let mut pace: Vec<f32> = words.iter().zip(&*found).filter_map(|(w, f)| f.map(|(s, e)| (e - s) as f32 / usual(w.0))).collect();
    if pace.len() < 6 {
        return strange;
    }
    pace.sort_by(f32::total_cmp);
    let pace = pace[pace.len() / 2].clamp(35.0, 140.0);
    for i in 1..words.len() {
        let (Some((s, mid)), Some((next, e))) = (found[i - 1], found[i]) else { continue };
        if next - mid > 30 || e - s < 100 {
            continue;
        }
        let odd = |d: i64, w: &str| (d.max(5) as f32 / (pace * usual(w))).ln().powi(2);
        // The last word before a pause is drawn out.
        let slow = if found.get(i + 1).copied().flatten().is_none_or(|n| n.0 - e > 100) { 1.35 } else { 1.0 };
        let score = |t: i64| {
            let p: f32 = start[i].get(((t + 5) / FRAME_MS) as usize).copied().unwrap_or(0.0);
            (p + 1e-5).ln() - RHYTHM * (odd(t - s, words[i - 1].0) + odd(((e - t) as f32 / slow) as i64, words[i].0))
        };
        let best = ((s + 20) / FRAME_MS..(e - 20) / FRAME_MS).map(|t| t * FRAME_MS - 5).max_by(|a, b| score(*a).total_cmp(&score(*b)));
        if let Some(t) = best.filter(|t| (t - next).abs() > 20 && score(*t) > score(next)) {
            found[i - 1] = Some((s, t));
            found[i] = Some((t, e));
        }
        let t = found[i].map_or(next, |f| f.0);
        strange[i] = odd(t - s, words[i - 1].0) + odd(((e - t) as f32 / slow) as i64, words[i].0);
    }
    strange
}

/// How likely each start and end is to lie more than `NEAR` frames from where
/// `path` put it, from all paths together.
fn doubts(ev: &[Vec<f32>], words: &[(&str, i64)], found: &mut [Option<(i64, i64)>]) -> Vec<[f32; 2]> {
    let mut states = vec![(None, Unit { sounds: 1, silent: true })];
    for (i, (t, _)) in words.iter().enumerate() {
        states.extend(units(t).into_iter().map(|u| (Some(i), u)));
        states.push((None, Unit { sounds: 1, silent: true }));
    }
    let (n, m) = (ev.len(), states.len());
    // Only words near the moment matter, which keeps long stretches quick.
    let mut first = vec![0usize; m];
    let mut near = 0;
    for (f, s) in first.iter_mut().zip(&states) {
        near = s.0.unwrap_or(near);
        *f = near;
    }
    let reach = |t: usize| {
        let ms = t as i64 * FRAME_MS;
        let a = words.partition_point(|w| w.1 < ms - 1000).saturating_sub(1);
        let b = words.partition_point(|w| w.1 < ms + 1000);
        (first.partition_point(|w| *w < a), first.partition_point(|w| *w <= b))
    };
    let skip = |j: usize| match states[j] {
        (None, _) => 0.0,
        (_, u) if u.silent => SOFT * WARM,
        _ => HARD * WARM,
    };
    let heard = |t: usize, j: usize| (0..32).filter(|c| states[j].1.sounds >> c & 1 == 1).filter_map(|c| ev[t].get(c)).copied().fold(FLOOR, f32::max) * WARM;
    let step = |t: usize, i: usize, j: usize| {
        let mut v: f32 = -(i + 1..j).map(skip).sum::<f32>();
        if let (Some(w), true) = (states[j].0, states[i].0 != states[j].0) {
            let off = t as i64 * FRAME_MS - words[w].1;
            v += if off.abs() > FAR_MS { -60.0 } else { -(0.5 * (off as f32 / SIGMA_MS).powi(2)).min(CAP) } * WARM;
        }
        v.exp()
    };
    // Scaled forward and backward sums.
    let mut fwd = vec![0f32; n * m];
    for t in 0..n {
        let (lo, hi) = reach(t);
        let mut sum = 0.0;
        for j in lo..hi {
            let before = if t == 0 { f32::from(j < 2) } else { (j.saturating_sub(4)..=j).map(|i| fwd[(t - 1) * m + i] * step(t, i, j)).sum() };
            let v = before * heard(t, j).exp();
            fwd[t * m + j] = v;
            sum += v;
        }
        fwd[t * m + lo..t * m + hi].iter_mut().for_each(|v| *v /= sum.max(1e-30));
    }
    let (mut start, mut end) = (vec![vec![0f32; n]; words.len()], vec![vec![0f32; n]; words.len()]);
    let mut after = vec![0f32; m];
    after[m.saturating_sub(2)..].fill(1.0);
    for t in (1..n).rev() {
        let (lo, hi) = reach(t);
        let mut now = vec![0f32; m];
        let mut moves = Vec::new();
        let (mut sum, mut total) = (0.0, 0.0);
        for j in lo..hi {
            let e = after[j] * heard(t, j).exp();
            for i in j.saturating_sub(4)..=j {
                let v = step(t, i, j) * e;
                now[i] += v;
                let through = v * fwd[(t - 1) * m + i];
                total += through;
                if states[i].0 != states[j].0 {
                    moves.push((states[i].0, states[j].0, through));
                }
            }
        }
        for (a, b, v) in moves {
            if let Some(a) = a {
                end[a][t] += v / total.max(1e-30);
            }
            if let Some(b) = b {
                start[b][t] += v / total.max(1e-30);
            }
        }
        now.iter().for_each(|v| sum += v);
        now.iter_mut().for_each(|v| *v /= sum.max(1e-30));
        after = now;
    }
    let strange = rhythm(words, found, &start);
    let odd = |w: usize| strange.get(w).map_or(0.0, |s| 1.0 - (-0.6 * (s - 0.9).max(0.0)).exp());
    let away = |p: &[f32], ms: i64| {
        let t = ((ms + 5) / FRAME_MS) as usize;
        let near: f32 = p[t.saturating_sub(NEAR).min(n)..(t + NEAR + 1).min(n)].iter().sum();
        (1.0 - near).clamp(0.0, 1.0)
    };
    found.iter().enumerate().map(|(w, f)| f.map_or([1.0; 2], |(s, e)| [if s < 5 { 0.0 } else { away(&start[w], s).max(odd(w)) }, if e + 10 >= n as i64 * FRAME_MS { 0.0 } else { away(&end[w], e).max(odd(w + 1)) }])).collect()
}

/// Moves word edges of one track onto the sound. `audio` is 16 kHz.
pub fn refine(audio: &[i16], heard: &mut [Heard]) {
    let whole = features(audio);
    let level: Vec<f32> = whole.iter().map(mean).collect();
    let top = percentile(&level, 0.90);
    let line = (percentile(&level, 0.05) + UP).max(percentile(&level, 0.95) - DOWN);
    let total = whole.len() as i64 * FRAME_MS;
    // Long pauses are safe places to start afresh, which keeps this quick.
    let mut from = 0;
    while from < heard.len() {
        let mut to = from + 1;
        while to < heard.len() && (heard[to].start_ms - heard[to - 1].end_ms < 900 || to - from < 2) && to - from < 120 {
            to += 1;
        }
        let low = if from == 0 { 0 } else { heard[from - 1].end_ms };
        let begin = (heard[from].start_ms - 700).max(low);
        let after = heard.get(to).map_or(total, |w| w.start_ms - 100);
        let end = (heard[to - 1].end_ms + 900).min(after).max(begin + 50).min(total);
        let (a, b) = ((begin / FRAME_MS) as usize, (end / FRAME_MS) as usize);
        if b > a {
            let ev = evidence(&whole[a.min(whole.len())..b.min(whole.len())], top);
            let near: Vec<(&str, i64)> = heard[from..to].iter().map(|w| (w.text.as_str(), w.start_ms - a as i64 * FRAME_MS)).collect();
            let mut found = path(&ev, &near);
            let doubt = doubts(&ev, &near, &mut found);
            for ((w, p), d) in heard[from..to].iter_mut().zip(found).zip(doubt) {
                w.d = d;
                if let Some((s, e)) = p {
                    w.start_ms = s + a as i64 * FRAME_MS;
                    w.end_ms = e + a as i64 * FRAME_MS;
                } else {
                    w.end_ms = w.start_ms + 40;
                }
            }
        }
        from = to;
    }
    settle(heard, &level, line, total);
}

/// Gives the room between words to whichever word is still sounding.
fn settle(heard: &mut [Heard], level: &[f32], line: f32, total: i64) {
    for i in 1..heard.len() {
        let floor = heard[i - 1].start_ms + 10;
        heard[i].start_ms = heard[i].start_ms.max(floor);
        heard[i].end_ms = heard[i].end_ms.max(heard[i].start_ms + 10);
        heard[i - 1].end_ms = heard[i - 1].end_ms.min(heard[i].start_ms);
    }
    let loud = |ms: i64| level.get((ms / FRAME_MS).max(0) as usize).is_some_and(|l| *l > line);
    for i in 0..heard.len() {
        let next = heard.get(i + 1).map_or(total, |w| w.start_ms);
        let most = next.min(heard[i].end_ms + 350);
        let mut e = heard[i].end_ms;
        while e < most && loud(e + 5) {
            e += FRAME_MS;
        }
        heard[i].end_ms = e.min(next).max(heard[i].end_ms);
        let before = if i > 0 { heard[i - 1].end_ms } else { 0 };
        let least = before.max(heard[i].start_ms - 120);
        let mut s = heard[i].start_ms;
        while s > least && loud(s - 5) {
            s -= FRAME_MS;
        }
        heard[i].start_ms = s.max(before).min(heard[i].start_ms);
    }
}

/// One microphone of a take.
pub struct Track {
    words: Vec<Heard>,
    /// Loudness of every 10 ms, dB.
    level: Vec<f32>,
}

impl Track {
    pub fn new(audio: &[i16], mut heard: Vec<Heard>) -> Self {
        heard.sort_by_key(|w| w.start_ms);
        refine(audio, &mut heard);
        let level: Vec<f32> = audio.chunks(HOP).map(|c| 10.0 * (c.iter().map(|x| (f32::from(*x) / 32768.0).powi(2)).sum::<f32>() / c.len() as f32 + 1e-10).log10()).collect();
        let sounds = unnamed(&level, &heard);
        heard.extend(sounds);
        heard.sort_by_key(|w| w.start_ms);
        Self { words: heard, level }
    }

    fn loudness(&self, s: i64, e: i64) -> f32 {
        let at = |ms: i64| ((ms / FRAME_MS).max(0) as usize).min(self.level.len());
        let v = &self.level[at(s)..at(e).max(at(s))];
        if v.is_empty() { -100.0 } else { v.iter().sum::<f32>() / v.len() as f32 }
    }
}

/// Sounds in the gaps that no word covers: an "um" the model tidied away, a
/// breath, a cough. They get a place on the tape with no text.
fn unnamed(level: &[f32], words: &[Heard]) -> Vec<Heard> {
    let floor = percentile(level, 0.10);
    let line = (floor + 12.0).max(percentile(level, 0.95) - 24.0);
    let mut out = Vec::new();
    let mut gap = |a: i64, b: i64| {
        let (mut run, mut quiet) = (None, 0);
        for t in a / FRAME_MS..=b / FRAME_MS {
            let on = t < b / FRAME_MS && level.get(t as usize).is_some_and(|l| *l > line);
            if on {
                run = Some((run.map_or(t, |r: (i64, i64)| r.0), t + 1));
                quiet = 0;
            } else if let Some((s, e)) = run {
                quiet += 1;
                if quiet > 6 || t == b / FRAME_MS {
                    if e - s >= 14 {
                        out.push(Heard { text: String::new(), start_ms: s * FRAME_MS, end_ms: e * FRAME_MS, p: 1.0, d: [0.0; 2] });
                    }
                    run = None;
                }
            }
        }
    };
    let mut at = 0;
    for w in words {
        if w.start_ms - at > 200 {
            gap(at + 30, w.start_ms - 30);
        }
        at = at.max(w.end_ms);
    }
    gap(at + 30, level.len() as i64 * FRAME_MS);
    out
}

/// All tracks' words in one list. When two microphones hear the same voice, the
/// quieter copy is dropped.
pub fn together(tracks: Vec<Track>) -> Vec<Word> {
    let mut out = Vec::new();
    for (k, t) in tracks.iter().enumerate() {
        for w in &t.words {
            let mine = t.loudness(w.start_ms, w.end_ms);
            let echo = tracks.iter().enumerate().filter(|(o, _)| *o != k).any(|(o, other)| {
                let theirs = other.loudness(w.start_ms, w.end_ms);
                let same = other.words.iter().any(|x| {
                    let shared = x.end_ms.min(w.end_ms) - x.start_ms.max(w.start_ms);
                    let near = shared * 2 > (x.end_ms - x.start_ms).min(w.end_ms - w.start_ms);
                    near && (w.text.is_empty() || crate::core::tidy::norm(&x.text) == crate::core::tidy::norm(&w.text))
                });
                same && (theirs > mine + 3.0 || (theirs - mine).abs() <= 3.0 && o < k && !w.text.is_empty())
            });
            if !echo {
                out.push(Word { t: w.text.clone(), s: w.start_ms, e: w.end_ms.max(w.start_ms + 10), p: w.p, v: k as u8, d: w.d });
            }
        }
    }
    out.sort_by_key(|w| (w.s, w.v));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(t: &str, s: i64, e: i64) -> Heard {
        Heard { text: t.into(), start_ms: s, end_ms: e, p: 1.0, d: [0.0; 2] }
    }

    #[test]
    fn the_classifier_file_fits_the_code() {
        let n = net();
        assert_eq!((n.size[0], n.size[3]), (BANDS * (2 * CONTEXT + 1), super::super::spell::CLASSES.len()));
        assert_eq!(include_bytes!("sounds.bin").len(), 4 * (4 + n.size[3] + n.layers.iter().map(|l| l.0.len() + l.1.len()).sum::<usize>()));
    }

    #[test]
    fn silence_and_nonsense_are_survived() {
        let mut none: Vec<Heard> = vec![];
        refine(&[], &mut none);
        let mut h = vec![w("hello", 0, 10), w("???", 10, 10), w("日本", 900, 950), w("late", 9000, 9900)];
        refine(&vec![0; 16_000], &mut h);
        assert!(h.windows(2).all(|p| p[0].end_ms <= p[1].start_ms), "{h:?}");
    }

    #[test]
    fn a_sound_without_words_gets_a_place() {
        let mut l = vec![-70.0; 500];
        l[100..200].fill(-20.0);
        l[300..330].fill(-22.0);
        l[400..405].fill(-20.0); // a click is too short
        let u = unnamed(&l, &[w("word", 1000, 2000)]);
        assert_eq!(u.iter().map(|w| (w.start_ms, w.end_ms)).collect::<Vec<_>>(), [(3000, 3300)]);
    }

    #[test]
    fn bleed_between_microphones_is_dropped() {
        let t = |db: f32, words| Track { words, level: vec![db; 300] };
        let all = together(vec![t(-20.0, vec![w("yes", 100, 400), w("sure", 500, 800)]), t(-40.0, vec![w("Yes,", 120, 410), w("no", 520, 800)])]);
        assert_eq!(all.iter().map(|w| (w.t.as_str(), w.v)).collect::<Vec<_>>(), [("yes", 0), ("sure", 0), ("no", 1)]);
    }
}
