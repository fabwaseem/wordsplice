// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Turns the edited text into a list of sound to play.
//!
//! The rules, in the order they matter:
//! 1. A word that was removed is never heard, and a word that was kept is whole.
//! 2. A cut keeps the longer of the two pauses around it, so sentences do not
//!    run into each other and the rhythm survives.
//! 3. Joins sit in the quiet part whenever there is one. When there is none the
//!    two sides are lined up wave to wave, so the pitch does not jump.
//! 4. If somebody else was talking at the same time, the word is replaced by
//!    the sound of the room and no time is removed.
use std::collections::HashMap;

use super::doc::{Doc, Material, Word};
use super::seam::{Seam, Side as Shore, Why};
use crate::core::speech::spell::units;
use crate::core::audio::RATE;

pub const MS: i64 = RATE as i64 / 1000;

/// Sound from a take. Times are samples.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    /// None is the sound of the room, used to lengthen a pause.
    pub take: Option<usize>,
    pub from: i64,
    pub len: i64,
    pub out: i64,
    /// Crossfade shared with the piece before, centred on `out`.
    pub fade: i64,
    /// How alike the two sides of that crossfade are, -1 to 1.
    pub alike: f32,
    /// The voice in charge of each track of the take.
    pub voices: Vec<u8>,
}

impl Piece {
    pub fn end(&self) -> i64 {
        self.out + self.len
    }
}

/// A stretch of one track that is replaced by the sound of the room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hush {
    pub take: usize,
    pub track: u8,
    pub from: i64,
    pub to: i64,
}

/// A join somebody can hear about: where it is and how it was judged.
#[derive(Debug, Clone, PartialEq)]
pub struct Splice {
    pub at_ms: i64,
    /// The words on either side.
    pub left: u32,
    pub right: u32,
    pub risk: u8,
    pub why: Vec<Why>,
    pub ok: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Plan {
    pub pieces: Vec<Piece>,
    pub hushes: Vec<Hush>,
    /// Where each kept word starts and ends in the finished programme, ms.
    pub words: HashMap<u32, (i64, i64)>,
    /// Stretches where somebody speaks, in samples, for ducking.
    pub speech: Vec<(i64, i64)>,
    /// Where the joins are, ms.
    pub joins: Vec<i64>,
    pub splices: Vec<Splice>,
    pub len: i64,
}

/// Lets the planner listen to the recordings around a join.
pub trait Peek {
    fn mono(&mut self, take: usize, at: i64, n: usize) -> Vec<f32>;
    /// The best place for a join near where the word times put it.
    fn seam(&mut self, _from: usize, _a: Shore, _to: usize, _b: Shore, _alt: u8) -> Option<Seam> {
        None
    }
}

/// Says nothing about the sound: joins stay where the word times put them.
pub struct Deaf;
impl Peek for Deaf {
    fn mono(&mut self, _: usize, _: i64, n: usize) -> Vec<f32> {
        vec![0.0; n]
    }
}

/// Two sides closer than this to speech count as a join inside a sentence.
const TIGHT: i64 = 12;

/// What a join has around it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Meet {
    /// Quiet on both sides, so a long, soft crossfade fits.
    Quiet,
    /// Speech right beside it on one side.
    Edge,
    /// Speech on both sides.
    Speech,
}

struct Side {
    /// Where the kept speech ends or begins, ms.
    edge: i64,
    /// Quiet available beyond it.
    room: i64,
}

/// End of everything kept up to `w`, and the quiet after it.
fn after(m: &Material, w: u32, take: usize, loud: i64) -> Side {
    let t = &m.takes[take];
    let edge = loud.max(m.words[w as usize].e);
    let next = m.words[w as usize + 1..(t.base + t.count) as usize].iter().map(|x| x.s).next().unwrap_or(t.len_ms);
    Side { edge, room: (next - edge).max(0) }
}

fn before(m: &Material, w: u32, take: usize) -> Side {
    let t = &m.takes[take];
    let edge = m.words[w as usize].s;
    // An earlier word of another voice can end later than the nearest one.
    let first = (w as usize).saturating_sub(12).max(t.base as usize);
    let prev = m.words[first..w as usize].iter().map(|x| x.e).max().unwrap_or(0);
    Side { edge, room: (edge - prev).max(0) }
}

fn overlap(a: &Word, b: &Word) -> i64 {
    (a.e.min(b.e) - a.s.max(b.s)).max(0)
}

struct Builder<'a> {
    m: &'a Material,
    peek: &'a mut dyn Peek,
    plan: Plan,
    out: i64,
    fade: i64,
    alike: f32,
    /// The piece being built.
    take: usize,
    from: i64,
    voices: Vec<u8>,
}

/// Much shorter or longer than the spelling allows, so its times are doubtful.
fn odd(w: &Word) -> bool {
    if w.t.is_empty() {
        return false;
    }
    let n = units(&w.t).iter().filter(|u| !u.silent).count() as i64;
    let d = w.e - w.s;
    d < 26 * n || d > 170 * n + 260
}

impl Builder<'_> {
    /// Joins the sound after word `x` to the sound before word `y`, at the
    /// place near there where it is hardest to hear.
    fn splice(&mut self, doc: &Doc, (x, l, tail): (u32, &Side, i64), (y, r, lead): (u32, &Side, i64), take: usize, gone: std::ops::Range<u32>, tone: i64) {
        let pick = doc.seams.get(&x).filter(|p| p.to == y).copied();
        let near = |w: u32, g: Option<u32>| odd(&self.m.words[w as usize]) || g.is_some_and(|g| odd(&self.m.words[g as usize]));
        // The edge of a kept word and of the removed word beside it are one place.
        let doubt = |w: u32, i: usize, g: Option<u32>| self.m.words[w as usize].d[i].max(g.map_or(0.0, |g| self.m.words[g as usize].d[1 - i]));
        let mut a = Shore { edge: l.edge, at: l.edge + tail, room: l.room, odd: near(x, gone.clone().next()), doubt: doubt(x, 1, gone.clone().next()), free: false };
        let mut b = Shore { edge: r.edge, at: r.edge - lead, room: r.room, odd: near(y, gone.clone().next_back()), doubt: doubt(y, 0, gone.clone().next_back()), free: false };
        if gone.is_empty() {
            // No word goes, so the only edges are those of the kept words. A
            // join well away from them does not depend on where exactly they lie.
            for (s, away) in [(&mut a, tail), (&mut b, lead)] {
                s.doubt *= (1.0 - (away - 40) as f32 / 120.0).clamp(0.0, 1.0);
                s.odd &= away < 160;
                s.free = away >= 200 && s.room >= 300;
            }
        }
        let s = self.peek.seam(self.take, a, take, b, pick.map_or(0, |p| p.alt)).unwrap_or(Seam { out: 0, back: 0, risk: 0, why: vec![] });
        let (out, back) = (a.at + s.out, b.at + s.back);
        let (t, d) = ((tail + s.out).max(0), (lead - s.back).max(0));
        // The room beyond the join counts too: a fade reaches both ways.
        let kind = if l.room.min(r.room) >= 30 && t.max(d) >= 30 { Meet::Quiet } else if t.max(d) >= TIGHT { Meet::Edge } else { Meet::Speech };
        self.join(out, take, back, kind, tone);
        let mut why = s.why;
        let mut risk = s.risk;
        // A new sentence that starts on the heels of the last one sounds cut.
        if tone == 0 && t + d < 110 && self.m.words[x as usize].t.ends_with(['.', '?', '!']) {
            why.push(Why::Rushed);
            risk = risk.saturating_add(35).min(100);
        }
        let at_ms = self.plan.joins.last().copied().unwrap_or(0);
        self.plan.splices.push(Splice { at_ms, left: x, right: y, risk, why, ok: pick.is_some_and(|p| p.ok) });
    }

    fn push(&mut self, take: Option<usize>, from: i64, len: i64) {
        if len <= 0 {
            return;
        }
        let first = self.plan.pieces.is_empty();
        let fade = if first { 0 } else { self.fade };
        self.plan.pieces.push(Piece { take, from, len, out: self.out, fade, alike: self.alike, voices: self.voices.clone() });
        self.out += len;
    }

    /// Ends the current piece at `out_ms` and starts another at `in_ms`.
    fn join(&mut self, out_ms: i64, take: usize, in_ms: i64, meet: Meet, tone: i64) {
        let end = (out_ms * MS).max(self.from);
        let old = self.take;
        self.push(Some(old), self.from, end - self.from);
        self.plan.joins.push(self.out / MS);
        let mut start = in_ms * MS;
        if tone > 0 {
            (self.fade, self.alike) = (30 * MS, 0.0);
            self.push(None, 0, tone * MS);
            self.plan.joins.push(self.out / MS);
        } else {
            self.fade = if meet == Meet::Quiet { 24 } else { 10 } * MS;
            (start, self.alike) = if meet == Meet::Speech { self.line_up(old, end, take, start) } else { (start, 0.0) };
        }
        self.take = take;
        self.from = start;
    }

    /// Moves the incoming side by up to 5 ms so that the waves meet in step.
    fn line_up(&mut self, a_take: usize, a_at: i64, b_take: usize, b_at: i64) -> (i64, f32) {
        const HALF: i64 = 5 * MS;
        const REACH: i64 = 5 * MS;
        let a = self.peek.mono(a_take, a_at - HALF, (HALF * 2) as usize);
        let b = self.peek.mono(b_take, b_at - HALF - REACH, ((HALF + REACH) * 2) as usize);
        let ea: f32 = a.iter().map(|x| x * x).sum();
        let mut best = (0i64, 0f32);
        for shift in (0..=REACH * 2).step_by(2) {
            let w = &b[shift as usize..][..a.len()];
            let (dot, eb) = a.iter().zip(w).fold((0f32, 0f32), |(d, e), (x, y)| (d + x * y, e + y * y));
            let r = dot / (ea * eb).sqrt().max(1e-6);
            if r > best.1 + 0.01 {
                best = (shift - REACH, r);
            }
        }
        if best.1 < 0.3 { (b_at, 0.0) } else { (b_at + best.0, best.1.min(1.0)) }
    }
}

pub fn plan(doc: &Doc, m: &Material, peek: &mut dyn Peek) -> Plan {
    let kept: Vec<u32> = doc.kept().collect();
    let who = doc.speakers(m);
    let voices_at = |take: usize, w: u32| -> Vec<u8> {
        let t = &m.takes[take];
        let at: Vec<u8> = t.tracks.iter().map(|k| doc.voices.iter().position(|v| v.id == k.voice).unwrap_or(0) as u8).collect();
        let mut at = at;
        // Only the track the word is on can be handed to another voice.
        if let Some(x) = at.get_mut(usize::from(m.words[w as usize].v)) {
            *x = who[w as usize];
        }
        at
    };
    let lead = doc.lead_ms * MS;
    let Some((&first, take)) = kept.first().and_then(|w| Some((w, m.take_of(*w)?))) else {
        return Plan { len: lead + doc.tail_ms * MS, ..Plan::default() };
    };
    let start = before(m, first, take);
    let mut b = Builder {
        m,
        peek,
        plan: Plan::default(),
        out: lead,
        fade: 0,
        alike: 0.0,
        take,
        from: (start.edge - start.room.min(80)) * MS,
        voices: voices_at(take, first),
    };
    // Position in the output for a time in the current piece.
    let mut loud = m.words[first as usize].e;
    let mut placed: Vec<(u32, i64, i64)> = Vec::with_capacity(kept.len());
    let place = |b: &Builder, w: u32, placed: &mut Vec<(u32, i64, i64)>| {
        let x = &b.m.words[w as usize];
        let at = |ms: i64| b.out + (ms * MS - b.from).max(0);
        placed.push((w, at(x.s), at(x.e)));
    };
    place(&b, first, &mut placed);
    for i in 1..kept.len() {
        let (x, y) = (kept[i - 1], kept[i]);
        let Some(ty) = m.take_of(y) else { continue };
        let mark = (b.take, b.from);
        let wy = &m.words[y as usize];
        let pause = doc.pauses.get(&x).copied();
        let same = ty == b.take && y > x;
        if same && y == x + 1 {
            // Nothing was removed here.
            let gap = wy.s - loud;
            match pause {
                Some(p) if gap >= 0 && p + 10 < gap => {
                    let tail = p * 55 / 100;
                    let side = |edge| Side { edge, room: gap / 2 };
                    b.splice(doc, (x, &side(loud), tail), (y, &side(wy.s), p - tail), ty, 0..0, 0);
                }
                Some(p) if gap >= 0 && p > gap + 10 => {
                    let mid = loud + gap / 2;
                    b.join(mid, ty, mid, Meet::Quiet, p - gap);
                }
                _ => {}
            }
        } else if same {
            let gone = x + 1..y;
            let near = |g: &Word| {
                let back = (i.saturating_sub(12)..i).map(|k| kept[k]);
                let ahead = (i..(i + 12).min(kept.len())).map(|k| kept[k]);
                back.chain(ahead).filter(|k| m.take_of(*k) == Some(ty)).map(|k| overlap(&m.words[k as usize], g)).sum::<i64>()
            };
            let busy = gone.clone().any(|g| {
                let g = &m.words[g as usize];
                near(g) > ((g.e - g.s) * 3 / 10).max(40)
            });
            let from = m.words[x as usize + 1].s;
            let to = gone.clone().map(|g| m.words[g as usize].e).max().unwrap_or(from);
            if busy {
                for g in gone {
                    let g = &m.words[g as usize];
                    b.plan.hushes.push(Hush { take: ty, track: g.v, from: (g.s - 8) * MS, to: (g.e + 8) * MS });
                }
                let (lo, hi) = (from.max(loud), to.min(wy.s));
                let mut at_ms = (b.out + lo * MS - b.from) / MS;
                if hi - lo > 150 {
                    b.join(lo, ty, hi, Meet::Edge, 0);
                    at_ms = b.plan.joins.last().copied().unwrap_or(at_ms);
                }
                let ok = doc.seams.get(&x).is_some_and(|p| p.to == y && p.ok);
                b.plan.splices.push(Splice { at_ms, left: x, right: y, risk: 15, why: vec![], ok });
            } else {
                let (l, r) = (after(m, x, ty, loud), before(m, y, ty));
                // Keep the longer pause; the other one goes with the words.
                let (mut tail, mut lead) = if l.room >= r.room {
                    (l.room - l.room.min(8), r.room.min(10))
                } else {
                    (l.room.min(10), r.room - r.room.min(8))
                };
                let mut tone = 0;
                if let Some(p) = pause {
                    let have = (tail + lead).max(1);
                    if p < have {
                        tail = tail * p / have;
                        lead = lead * p / have;
                    } else {
                        tone = p - have;
                    }
                }
                b.splice(doc, (x, &l, tail), (y, &r, lead), ty, gone, if tone > 10 { tone } else { 0 });
            }
        } else {
            // Moved, or another recording.
            let (l, r) = (after(m, x, b.take, loud), before(m, y, ty));
            let (mut tail, mut lead) = (l.room.min(260), r.room.min(140));
            let mut tone = 0;
            if let Some(p) = pause {
                let have = (tail + lead).max(1);
                if p < have {
                    tail = tail * p / have;
                    lead = lead * p / have;
                } else {
                    tone = p - have;
                }
            }
            b.splice(doc, (x, &l, tail), (y, &r, lead), ty, 0..0, if tone > 10 { tone } else { 0 });
            loud = 0;
        }
        let v = voices_at(ty, y);
        if v != b.voices {
            if (b.take, b.from) != mark {
                b.voices = v; // the join just made is also the change of voice
            } else {
                let mid = if wy.s > loud { (loud + wy.s) / 2 } else { wy.s };
                let joins = b.plan.joins.len();
                b.join(mid, ty, mid, Meet::Edge, 0);
                b.alike = 1.0;
                b.fade = 10 * MS;
                b.plan.joins.truncate(joins); // not something anybody cut
                b.voices = v;
            }
        }
        loud = if ty == b.take && loud > 0 { loud.max(wy.e) } else { wy.e };
        place(&b, y, &mut placed);
    }
    if let Some(&last) = kept.last() {
        let s = after(m, last, b.take, loud);
        let end = (s.edge + s.room.min(180)) * MS;
        let (t, from) = (b.take, b.from);
        b.push(Some(t), from, end - from);
    }
    let mut plan = b.plan;
    plan.len = b.out + doc.tail_ms * MS;
    plan.hushes.sort_by_key(|h| (h.take, h.track, h.from));
    plan.hushes.dedup_by(|b, a| {
        let joined = a.take == b.take && a.track == b.track && b.from <= a.to + 60 * MS;
        if joined {
            a.to = a.to.max(b.to);
        }
        joined
    });
    for (w, s, e) in placed {
        plan.words.insert(w, (s / MS, e / MS));
        match plan.speech.last_mut() {
            Some(l) if s <= l.1 + 700 * MS => l.1 = l.1.max(e),
            _ => plan.speech.push((s, e)),
        }
    }
    plan
}
