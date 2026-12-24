// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Finds the place for each join where it is hardest to hear, and says how sure
//! it is that nobody will notice.
//!
//! Word times are good to about 20 ms, which is not always enough. So both
//! sides of a cut are searched for a pair of moments that are quiet, alike in
//! colour and level, outside a breath, and close to the rhythm that was there.
//! Afterwards the finished join is judged by what a listener would notice.
//! tests/cuts.rs measures how well those judgements match the truth.
use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex};
use serde::Serialize;

use super::plan::MS;

const HOP: i64 = 5 * MS;
const WIN: usize = 960;
const FFT: usize = 1024;
const BANDS: usize = 18;
/// How far a join may wander from where the word times put it.
const REACH: i64 = 45;
const FAR: i64 = 150;
/// Sound looked at on both sides, ms.
pub const AROUND: i64 = 420;

/// What a listener might notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Why {
    /// The cut lies inside flowing speech.
    Tight,
    /// A sound of the removed words may still be there.
    Leftover,
    /// A kept word may have lost its start or end.
    Clipped,
    Pitch,
    Level,
    /// The sound of the room changes.
    Room,
    Breath,
    /// The two sides follow each other faster than this speaker talks.
    Rushed,
    /// The speech model was unsure where these words lie.
    Unsure,
}

/// One side of a join: times are ms within its take.
#[derive(Debug, Clone, Copy)]
pub struct Side {
    /// Where the kept speech ends or begins.
    pub edge: i64,
    /// Where the word times would put the join.
    pub at: i64,
    /// Quiet that may be used beyond the edge.
    pub room: i64,
    /// The words here look shorter or longer than their spelling allows.
    pub odd: bool,
    /// Chance that the edge lies somewhere else.
    pub doubt: f32,
    /// A long pause lies around it, so the join may look further for a good place.
    pub free: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Seam {
    /// Move the two sides by this much, ms.
    pub out: i64,
    pub back: i64,
    /// 0 is inaudible, 100 is certainly heard.
    pub risk: u8,
    pub why: Vec<Why>,
}

/// Joins above this are played to a person.
pub const ASK: u8 = 50;

pub struct Ear {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    bands: Vec<(usize, usize)>,
}

impl Default for Ear {
    fn default() -> Self {
        let mel = |f: f32| 1127.0 * (1.0 + f / 700.0).ln();
        let hz = |m: f32| 700.0 * ((m / 1127.0).exp() - 1.0);
        let edge = |i: usize| (hz(mel(90.0) + (mel(9000.0) - mel(90.0)) * i as f32 / BANDS as f32) / 48_000.0 * FFT as f32) as usize;
        Self {
            fft: RealFftPlanner::new().plan_fft_forward(FFT),
            window: (0..WIN).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / WIN as f32).cos()).collect(),
            bands: (0..BANDS).map(|i| (edge(i).max(1), edge(i + 1).max(edge(i) + 1))).collect(),
        }
    }
}

#[derive(Clone)]
struct Frame {
    db: f32,
    colour: [f32; BANDS],
}

/// Everything known about one side, in 5 ms frames. Frame 0 starts at `from`.
struct Heard {
    from: i64,
    frames: Vec<Frame>,
    sound: Vec<f32>,
}

impl Heard {
    fn at(&self, ms: i64) -> usize {
        (((ms - self.from) * MS / HOP).max(0) as usize).min(self.frames.len().saturating_sub(1))
    }
    fn db(&self, ms: i64) -> f32 {
        self.frames.get(self.at(ms)).map_or(-90.0, |f| f.db)
    }
    fn span(&self, a: i64, b: i64) -> &[Frame] {
        let (a, b) = (self.at(a), self.at(b.max(a)));
        self.frames.get(a..b).unwrap_or_default()
    }
}

impl Ear {
    fn hear(&self, from: i64, sound: Vec<f32>) -> Heard {
        let (mut b, mut s) = (self.fft.make_input_vec(), self.fft.make_output_vec());
        let n = sound.len() / HOP as usize;
        let frames = (0..n)
            .map(|t| {
                let mid = t as i64 * HOP;
                b.fill(0.0);
                for (i, w) in self.window.iter().enumerate() {
                    let k = mid + i as i64 - WIN as i64 / 2;
                    b[i] = usize::try_from(k).ok().and_then(|k| sound.get(k)).copied().unwrap_or(0.0) * w;
                }
                let mut f = Frame { db: -90.0, colour: [-90.0; BANDS] };
                if self.fft.process(&mut b, &mut s).is_ok() {
                    let mut all = 0.0;
                    for (c, (lo, hi)) in f.colour.iter_mut().zip(&self.bands) {
                        let e: f32 = s[*lo..*hi].iter().map(|x| x.norm_sqr()).sum::<f32>() / (WIN * WIN / 8) as f32;
                        all += e;
                        *c = 10.0 * (e + 1e-9).log10();
                    }
                    f.db = 10.0 * (all + 1e-9).log10();
                }
                f
            })
            .collect();
        Heard { from, frames, sound }
    }

    /// How loud somebody talks, dB, from a moment of their words.
    pub fn voice(&self, sound: Vec<f32>) -> f32 {
        let mut v: Vec<f32> = self.hear(0, sound).frames.iter().map(|f| f.db).collect();
        v.sort_by(f32::total_cmp);
        v.get((v.len().saturating_sub(1) as f32 * 0.8) as usize).copied().unwrap_or(-90.0)
    }

    /// `a` gives sound around the outgoing side and `b` around the incoming one,
    /// both from `AROUND` ms before their join to `AROUND` after. `alt` 0 is the
    /// best place, 1 the next one that is clearly different, and so on.
    ///
    /// `voice` is how loud the words themselves are, from [`Ear::voice`]. Without
    /// it a join deep in a pause would take the hiss around it for speech.
    pub fn choose(&self, a: Side, b: Side, sound_a: Vec<f32>, sound_b: Vec<f32>, voice: f32, alt: u8) -> Seam {
        let ha = self.hear(a.at - AROUND, sound_a);
        let hb = self.hear(b.at - AROUND, sound_b);
        let mut levels: Vec<f32> = ha.frames.iter().chain(&hb.frames).map(|f| f.db).collect();
        levels.sort_by(f32::total_cmp);
        let pick = |p: f32| levels.get((levels.len().saturating_sub(1) as f32 * p) as usize).copied().unwrap_or(-90.0);
        let top = pick(0.92).max(voice);
        let floor = pick(0.05).clamp(top - 48.0, top - 30.0);
        let range = (top - floor).max(12.0);

        // Never more than 20 ms into a kept word; past the edge as far as there
        // is quiet, or 35 ms when the next sound follows at once.
        let reach = if a.free && b.free { FAR } else { REACH };
        let span_a = ((a.edge - 20).max(a.at - reach), (a.edge + a.room.max(35)).min(a.at + reach));
        let span_b = ((b.edge - b.room.max(35)).max(b.at - reach), (b.edge + 20).min(b.at + reach));
        let steps = |s: (i64, i64), mid: i64| -> Vec<i64> { (-(reach / 5)..=reach / 5).map(|k| mid + k * 5).filter(|t| *t >= s.0 && *t <= s.1 || *t == mid).collect() };
        let ca = steps(span_a, a.at);
        let cb = steps(span_b, b.at);
        let distance = |x: &Frame, y: &Frame| x.colour.iter().zip(&y.colour).map(|(p, q)| (p.max(floor - 12.0) - q.max(floor - 12.0)).abs()).sum::<f32>() / BANDS as f32;
        let loose = 28.0 * reach as f32 / REACH as f32;
        let mut all: Vec<(f32, i64, i64)> = Vec::with_capacity(ca.len() * cb.len());
        for i in &ca {
            let x = &ha.frames[ha.at(*i)];
            for j in &cb {
                let y = &hb.frames[hb.at(*j)];
                let quiet = ((x.db - floor).max(0.0) + (y.db - floor).max(0.0)) / range;
                let unlike = distance(x, y) / 10.0;
                let step = (x.db - y.db).abs() / 12.0;
                let off = (((i - a.at) as f32 / loose).powi(2) + ((j - b.at) as f32 / loose).powi(2)) * 0.35;
                let rhythm = (((i - a.at) - (j - b.at)) as f32 / 60.0).powi(2) * 0.4;
                all.push((quiet * 1.6 + unlike + step * 0.5 + off + rhythm, *i, *j));
            }
        }
        all.sort_by(|p, q| p.0.total_cmp(&q.0));
        let mut taken: Vec<(i64, i64)> = Vec::new();
        for (_, i, j) in &all {
            if taken.iter().all(|(p, q)| (p - i).abs() + (q - j).abs() >= 25) {
                taken.push((*i, *j));
            }
            if taken.len() > usize::from(alt) {
                break;
            }
        }
        let (i, j) = taken.get(usize::from(alt) % taken.len().max(1)).copied().unwrap_or((a.at, b.at));
        let (risk, why) = judge(&ha, &hb, a, b, i, j, floor, top, &distance);
        Seam { out: i - a.at, back: j - b.at, risk, why }
    }
}

/// Pitch in Hz of 30 ms of sound, or nothing where there is no clear voice.
fn pitch(x: &[f32]) -> Option<f32> {
    // One sample in four is plenty below 400 Hz.
    let x: Vec<f32> = x.chunks(4).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    let n = x.len() / 2;
    let e: f32 = x[..n].iter().map(|v| v * v).sum();
    if n < 180 || e < 1e-4 {
        return None;
    }
    let r = |lag: usize| {
        let (d, f) = x[..n].iter().zip(&x[lag..]).fold((0.0, 0.0), |(d, f), (p, q)| (d + p * q, f + q * q));
        d / (e * f).sqrt().max(1e-9)
    };
    let all: Vec<f32> = (30..170.min(n)).map(r).collect();
    let best = all.iter().copied().fold(0.0, f32::max);
    if best < 0.6 {
        return None;
    }
    // The first strong peak, or the answer may be an octave low.
    let k = (1..all.len().saturating_sub(1)).find(|k| all[*k] > best * 0.9 && all[*k] >= all[k - 1] && all[*k] >= all[k + 1])?;
    Some(12_000.0 / (k + 30) as f32)
}

#[expect(clippy::too_many_arguments, reason = "one judgement, taken from one place")]
fn judge(ha: &Heard, hb: &Heard, a: Side, b: Side, i: i64, j: i64, floor: f32, top: f32, distance: &dyn Fn(&Frame, &Frame) -> f32) -> (u8, Vec<Why>) {
    let range = (top - floor).max(12.0);
    let part = |db: f32| ((db - floor) / range).clamp(0.0, 1.0);
    let (la, lb) = (part(ha.db(i)), part(hb.db(j)));
    let mut why: Vec<(f32, Why)> = Vec::new();
    let speech = la.min(lb);
    // Loud on both sides: the join sits in a voice.
    if speech > 0.45 {
        why.push((15.0 + 50.0 * (speech - 0.45), Why::Tight));
        let mid = |h: &Heard, t: i64| {
            let k = ((t - h.from) * MS).max(0) as usize;
            h.sound.get(k.saturating_sub(720)..(k + 720).min(h.sound.len())).and_then(pitch)
        };
        if let (Some(p), Some(q)) = (mid(ha, i - 15), mid(hb, j + 15)) {
            let jump = 12.0 * (p / q).log2().abs();
            if jump > 2.5 {
                why.push(((jump * 12.0).min(80.0), Why::Pitch));
            }
        }
        let unlike = distance(&ha.frames[ha.at(i)], &hb.frames[hb.at(j)]);
        if unlike > 9.0 {
            why.push(((unlike - 9.0) * 4.0, Why::Clipped));
        }
    } else if la.max(lb) > 0.62 && (la - lb).abs() > 0.4 {
        // Loud against quiet: a word starts or stops too suddenly.
        why.push((60.0 * (la - lb).abs(), Why::Clipped));
    }
    // Sound in what should be a pause.
    let mut stray = |h: &Heard, from: i64, to: i64| {
        let f = h.span(from, to);
        let loud = f.iter().filter(|x| part(x.db) > 0.5).count();
        let soft = f.iter().filter(|x| part(x.db) > 0.22 && x.colour[12..].iter().sum::<f32>() / 6.0 > x.colour[..6].iter().sum::<f32>() / 6.0 - 4.0).count();
        if loud >= 4 {
            why.push((85.0 + loud as f32, Why::Leftover));
        } else if soft >= 8 && part(h.db(to)) > 0.2 {
            why.push((30.0, Why::Breath));
        }
    };
    stray(ha, a.edge + 25, i);
    stray(hb, j, b.edge - 25);
    // The room itself, where both sides have some.
    let quietest = |h: &Heard, from: i64, to: i64| h.span(from, to).iter().min_by(|p, q| p.db.total_cmp(&q.db)).cloned();
    if a.room > 60 && b.room > 60
        && let (Some(p), Some(q)) = (quietest(ha, a.edge, i), quietest(hb, j, b.edge))
        && (p.db - q.db).abs() > 9.0
        && p.db.max(q.db) > -62.0
    {
        why.push(((p.db - q.db).abs() * 3.0, Why::Room));
    }
    let voice = |f: &[Frame]| {
        let v: Vec<f32> = f.iter().map(|x| x.db).filter(|d| part(*d) > 0.6).collect();
        (v.len() > 10).then(|| v.iter().sum::<f32>() / v.len() as f32)
    };
    if let (Some(p), Some(q)) = (voice(ha.span(i - 350, i)), voice(hb.span(j, j + 350)))
        && (p - q).abs() > 7.0
    {
        why.push((((p - q).abs() - 4.0) * 5.0, Why::Level));
    }
    // What the sound alone shows is a hint; where the words lie matters more.
    let doubt = a.doubt.max(b.doubt);
    let heard = why.iter().map(|w| w.0).sum::<f32>() * 0.6;
    if doubt > 0.15 || a.odd || b.odd {
        why.push(((doubt * 95.0).max(if a.odd || b.odd { 30.0 } else { 0.0 }), Why::Unsure));
    }
    why.sort_by(|p, q| q.0.total_cmp(&p.0));
    let unsure = why.iter().find(|w| w.1 == Why::Unsure).map_or(0.0, |w| w.0);
    // Two independent chances of being heard.
    let risk = 100.0 * (1.0 - (1.0 - heard.min(100.0) / 100.0) * (1.0 - unsure.min(100.0) / 100.0));
    (risk as u8, why.into_iter().filter(|w| w.0 > 8.0).map(|w| w.1).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(edge: i64, at: i64, room: i64) -> Side {
        Side { edge, at, room, odd: false, doubt: 0.0, free: false }
    }
    /// A hum of `hz` that stops at `off` ms, over a quiet room.
    fn talk(hz: f32, on: std::ops::Range<i64>) -> Vec<f32> {
        (0..AROUND * 2 * MS).map(|i| {
            let t = i as f32 / 48_000.0;
            let v = if on.contains(&(i / MS)) { (1..9).map(|h| (std::f32::consts::TAU * hz * h as f32 * t).sin() / h as f32).sum::<f32>() * 0.15 } else { 0.0 };
            v + ((i * 7919 % 1013) as f32 / 1013.0 - 0.5) * 0.0008
        }).collect()
    }

    #[test]
    fn a_wrong_word_edge_is_corrected() {
        // The voice really stops 25 ms after the word time says so.
        let s = Ear::default().choose(side(1000, 1000, 0), side(5000, 4990, 10), talk(120.0, 0..AROUND + 25), talk(120.0, AROUND + 15..840), -90.0, 0);
        assert!(s.out >= 15, "{s:?}");
        assert!(s.risk < ASK, "{s:?}");
    }

    #[test]
    fn doubts_are_named() {
        let e = Ear::default();
        let clean = e.choose(side(1000, 1200, 200), side(5000, 4990, 10), talk(120.0, 0..220), talk(120.0, AROUND + 10..840), -90.0, 0);
        assert!(clean.risk < 25, "{clean:?}");
        let pitch = e.choose(side(1000, 1000, 0), side(5000, 5000, 0), talk(110.0, 0..840), talk(190.0, 0..840), -90.0, 0);
        assert!(pitch.why.contains(&Why::Pitch) && pitch.risk >= ASK, "{pitch:?}");
        let left = e.choose(side(1000, 1200, 200), side(5000, 4990, 10), talk(120.0, 270..380), talk(120.0, AROUND + 10..840), -90.0, 0);
        assert!(left.why.contains(&Why::Leftover) && left.risk >= ASK, "{left:?}");
    }

    #[test]
    fn another_try_is_really_different() {
        let e = Ear::default();
        let f = |alt| e.choose(side(1000, 1000, 0), side(5000, 5000, 0), talk(110.0, 0..840), talk(120.0, 0..840), -90.0, alt);
        let (p, q) = (f(0), f(1));
        assert!((p.out - q.out).abs() + (p.back - q.back).abs() >= 25, "{p:?} {q:?}");
    }

    #[test]
    fn a_join_deep_in_a_pause_is_not_taken_for_speech() {
        // Half a second of hiss on both sides, and the words far outside.
        let hiss = |seed: u64| {
            let mut n = seed;
            (0..AROUND * 2 * MS).map(|_| { n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1); ((n >> 40) as f32 / 16_777_216.0 - 0.5) * 0.004 }).collect::<Vec<f32>>()
        };
        let e = Ear::default();
        let voice = e.voice(talk(120.0, 0..840));
        let s = e.choose(Side { free: true, ..side(1000, 1450, 3000) }, Side { free: true, ..side(9000, 8550, 3000) }, hiss(1), hiss(2), voice, 0);
        assert!(s.risk < 20, "{s:?}");
    }
}
