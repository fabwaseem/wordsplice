// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Mixes voices, room sound and music at any point of the programme.
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::voice::{Cache, Recipe, VoiceReader};
use crate::core::audio::RATE;
use crate::core::audio::wav::WavReader;
use crate::core::dsp::chain::Profile;
use crate::core::dsp::db_to_gain;
use crate::core::edit::doc::{Clip, Doc, Material};
use crate::core::edit::plan::{MS, Peek, Piece, Plan};
use crate::core::edit::seam::{AROUND, Ear, Seam, Side};

/// What the mixer needs to know about a stored sound file.
#[derive(Debug, Clone)]
pub struct SourceInfo {
    pub path: PathBuf,
    pub profile: Arc<Profile>,
    /// The quietest natural stretch: start and length in samples.
    pub tone: (i64, i64),
}

/// Everything about the programme except where we are in it.
pub struct Scene {
    pub plan: Plan,
    pub sources: HashMap<String, SourceInfo>,
    /// For each take, each track: source id and shift in samples.
    pub takes: Vec<Vec<(String, i64)>>,
    /// Speech loudness of a source for one voice, when several share a track.
    pub shared: HashMap<(String, u8), Arc<Profile>>,
    pub voices: Vec<crate::core::edit::doc::Voice>,
    pub clips: Vec<(Clip, i64)>,
    /// Where every clip starts, silent ones too, in the document's order.
    pub starts: Vec<i64>,
}

impl Scene {
    pub fn new(doc: &Doc, m: &Material, sources: HashMap<String, SourceInfo>, plan: Plan) -> Self {
        let takes = m.takes.iter().map(|t| t.tracks.iter().map(|k| (k.source.clone(), k.offset_ms * MS)).collect()).collect();
        let clips = doc
            .music
            .iter()
            .filter(|c| !c.mute)
            .map(|c| (c.clone(), clip_start(c, &plan, doc) * MS))
            .collect();
        let starts = doc.music.iter().map(|c| clip_start(c, &plan, doc)).collect();
        Self { starts, plan, sources, takes, shared: HashMap::new(), voices: doc.voices.clone(), clips }
    }

    /// The programme ends when the last sound does.
    pub fn len(&self) -> i64 {
        self.clips.iter().map(|(c, at)| at + c.len_ms * MS).max().unwrap_or(0).max(self.plan.len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn heard(&self, v: u8) -> bool {
        let solo = self.voices.iter().any(|v| v.solo);
        self.voices.get(usize::from(v)).is_none_or(|x| !x.mute && (!solo || x.solo))
    }
}

/// Where a clip starts, in milliseconds. A clip tied to a word that was cut
/// holds on to the nearest word before it that is still there.
pub fn clip_start(c: &Clip, plan: &Plan, doc: &Doc) -> i64 {
    let anchor = if c.at_end { plan.speech.last().map_or(0, |s| s.1) / MS } else { c.word.map_or(0, |w| word_time(w, plan, doc)) };
    (anchor + c.shift_ms).max(0)
}

pub fn word_time(w: u32, plan: &Plan, doc: &Doc) -> i64 {
    if let Some((s, _)) = plan.words.get(&w) {
        return *s;
    }
    // Walk back along the tape from where the word lies.
    let mut before = None;
    for r in &doc.tape {
        if r.a <= w && w < r.b {
            break;
        }
        if r.cut.is_none() {
            before = Some(r.b - 1);
        }
    }
    before.and_then(|b| plan.words.get(&b)).map_or(doc.lead_ms, |x| x.1)
}

/// Reads the raw recordings for the planner, loudest track first.
pub struct TakePeek<'a> {
    pub sources: &'a HashMap<String, SourceInfo>,
    pub m: &'a Material,
    pub open: HashMap<String, WavReader>,
    pub ear: Ear,
    /// Joins that were worked out before.
    pub memo: Arc<Seams>,
}

/// Finished joins, so that an edit only costs what it changed.
pub type Seams = Mutex<HashMap<(usize, [i64; 3], usize, [i64; 3], u8), Seam>>;

impl<'a> TakePeek<'a> {
    pub fn new(sources: &'a HashMap<String, SourceInfo>, m: &'a Material, memo: Arc<Seams>) -> Self {
        Self { sources, m, open: HashMap::new(), ear: Ear::default(), memo }
    }
}

impl Peek for TakePeek<'_> {
    fn mono(&mut self, take: usize, at: i64, n: usize) -> Vec<f32> {
        let mut sum = vec![0f32; n];
        for t in self.m.takes.get(take).map_or(&[][..], |t| &t.tracks) {
            if !self.open.contains_key(&t.source) {
                let Some(r) = self.sources.get(&t.source).and_then(|s| WavReader::open(&s.path).ok()) else { continue };
                self.open.insert(t.source.clone(), r);
            }
            if let Some(Ok(v)) = self.open.get_mut(&t.source).map(|r| r.read_mono(at - t.offset_ms * MS, n)) {
                sum.iter_mut().zip(v).for_each(|(s, x)| *s += x);
            }
        }
        sum
    }

    fn seam(&mut self, from: usize, a: Side, to: usize, b: Side, alt: u8) -> Option<Seam> {
        // Doubt belongs to the words, so equal edges always carry the same one.
        let key = (from, [a.edge, a.at, a.room], to, [b.edge, b.at, b.room], alt);
        let memo = self.memo.clone();
        if let Some(s) = memo.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&key) {
            return Some(s.clone());
        }
        let n = (AROUND * 2 * MS) as usize;
        let (x, y) = (self.mono(from, (a.at - AROUND) * MS, n), self.mono(to, (b.at - AROUND) * MS, n));
        const WORD: i64 = 300;
        let len = (WORD * MS) as usize;
        let (p, q) = (self.mono(from, (a.edge - WORD) * MS, len), self.mono(to, b.edge * MS, len));
        let voice = self.ear.voice(p).max(self.ear.voice(q));
        let s = self.ear.choose(a, b, x, y, voice, alt);
        memo.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(key, s.clone());
        Some(s)
    }
}

/// Turns music down before somebody speaks and lets it back afterwards.
fn duck_gain(speech: &[(i64, i64)], at: i64, db: f32) -> f32 {
    const DOWN: i64 = 350 * MS;
    const UP: i64 = 900 * MS;
    let i = speech.partition_point(|s| s.1 < at);
    let mut depth = 0f32;
    if let Some((s, _)) = speech.get(i) {
        depth = if at >= *s { 1.0 } else { 1.0 - (s - at) as f32 / DOWN as f32 };
    }
    if let Some((_, e)) = i.checked_sub(1).and_then(|k| speech.get(k)) {
        depth = depth.max(1.0 - (at - e) as f32 / UP as f32);
    }
    let d = depth.clamp(0.0, 1.0);
    db_to_gain(-db * d * d * (3.0 - 2.0 * d))
}

fn curve_db(c: &Clip, ms: f32) -> f32 {
    let i = c.curve.partition_point(|p| p.at as f32 <= ms);
    match (i.checked_sub(1).and_then(|k| c.curve.get(k)), c.curve.get(i)) {
        (Some(a), Some(b)) => a.db + (b.db - a.db) * ((ms - a.at as f32) / (b.at - a.at).max(1) as f32),
        (Some(p), None) | (None, Some(p)) => p.db,
        (None, None) => 0.0,
    }
}

/// Clip volume at a position inside it, without ducking.
pub fn clip_gain(c: &Clip, ms: f32) -> f32 {
    let fade = |t: f32, len: i64| if len <= 0 { 1.0 } else { (t / len as f32).clamp(0.0, 1.0) };
    let (a, b) = (fade(ms, c.fade_in), fade(c.len_ms as f32 - ms, c.fade_out));
    let s = |x: f32| (x * std::f32::consts::FRAC_PI_2).sin();
    db_to_gain(c.gain + curve_db(c, ms)) * s(a) * s(b)
}

/// Gains for the old and new side of a crossfade that keep the loudness even,
/// whether the two sides are alike (one voice) or not (room noise).
fn cross(f: f32, alike: f32) -> (f32, f32) {
    let s = 0.5 - 0.5 * (f.clamp(0.0, 1.0) * std::f32::consts::PI).cos();
    let (a, b) = (1.0 - s, s);
    let k = (a * a + b * b + 2.0 * a * b * alike.clamp(0.0, 1.0)).max(0.25).sqrt();
    (a / k, b / k)
}

pub struct Mixer {
    scene: Arc<Scene>,
    cache: Arc<Cache>,
    voices: HashMap<(String, u8), VoiceReader>,
    music: HashMap<String, WavReader>,
    tmp: Vec<f32>,
    side: Vec<f32>,
}

impl Mixer {
    pub fn new(scene: Arc<Scene>, cache: Arc<Cache>) -> Self {
        Self { scene, cache, voices: HashMap::new(), music: HashMap::new(), tmp: Vec::new(), side: Vec::new() }
    }

    pub fn len(&self) -> i64 {
        self.scene.len()
    }

    pub fn is_empty(&self) -> bool {
        self.scene.is_empty()
    }

    fn voice(&mut self, source: &str, v: u8) -> io::Result<Option<&mut VoiceReader>> {
        let key = (source.to_owned(), v);
        if !self.voices.contains_key(&key) {
            let (Some(s), Some(voice)) = (self.scene.sources.get(source), self.scene.voices.get(usize::from(v))) else { return Ok(None) };
            let profile = self.scene.shared.get(&key).unwrap_or(&s.profile).clone();
            let r = VoiceReader::open(Recipe::new(&s.path, voice.clean.clone(), profile), self.cache.clone())?;
            self.voices.insert(key.clone(), r);
        }
        Ok(self.voices.get_mut(&key))
    }

    /// The quiet of the room, repeated without a seam.
    fn tone(&mut self, source: &str, v: u8, at: i64, out: &mut [f32]) -> io::Result<()> {
        out.fill(0.0);
        let Some((from, len)) = self.scene.sources.get(source).map(|s| s.tone) else { return Ok(()) };
        let lap = (len / 4).min(200 * MS);
        let step = len - lap;
        if step < 20 * MS {
            return Ok(());
        }
        let mut buf = std::mem::take(&mut self.side);
        let mut k = at.div_euclid(step);
        while k * step < at + out.len() as i64 {
            // Copy k covers k*step .. k*step+len and fades at both ends.
            let start = (k * step).max(at);
            let end = (k * step + len).min(at + out.len() as i64);
            buf.resize((end - start).max(0) as usize, 0.0);
            if let Some(r) = self.voice(source, v)? {
                r.read(from + start - k * step, &mut buf)?;
            }
            for (i, x) in buf.iter().enumerate() {
                let p = start + i as i64 - k * step;
                let g = |t: i64| ((t as f32 / lap as f32).min(1.0) * std::f32::consts::FRAC_PI_2).sin();
                out[(start - at) as usize + i] += x * g(p) * g(len - p);
            }
            k += 1;
        }
        // The copy before the first one still fades out over our beginning.
        let first = at.div_euclid(step) - 1;
        let start = at;
        let end = (first * step + len).min(at + out.len() as i64);
        if end > start {
            buf.resize((end - start) as usize, 0.0);
            if let Some(r) = self.voice(source, v)? {
                r.read(from + start - first * step, &mut buf)?;
            }
            for (i, x) in buf.iter().enumerate() {
                let p = start + i as i64 - first * step;
                out[i] += x * (((len - p) as f32 / lap as f32).min(1.0) * std::f32::consts::FRAC_PI_2).sin();
            }
        }
        self.side = buf;
        Ok(())
    }

    /// Adds one piece, faded at both ends, to a mono buffer starting at `at`.
    fn piece(&mut self, i: usize, at: i64, out: &mut [f32]) -> io::Result<()> {
        let scene = self.scene.clone();
        let p: &Piece = &scene.plan.pieces[i];
        let next = scene.plan.pieces.get(i + 1);
        let (fin, fout) = (p.fade / 2, next.map_or(0, |n| n.fade / 2));
        let start = (p.out - fin).max(at);
        let end = (p.end() + fout).min(at + out.len() as i64);
        if end <= start {
            return Ok(());
        }
        let n = (end - start) as usize;
        let mut one = std::mem::take(&mut self.tmp);
        one.resize(n, 0.0);
        let mut all = vec![0f32; n];
        // Room sound belongs to the take beside it.
        let take = p.take.or_else(|| scene.plan.pieces[..i].iter().rev().find_map(|p| p.take)).unwrap_or(0);
        for (t, (source, shift)) in scene.takes.get(take).map_or(&[][..], |t| t).iter().enumerate() {
            let v = p.voices.get(t).copied().unwrap_or(0);
            if !scene.heard(v) {
                continue;
            }
            let gain = scene.voices.get(usize::from(v)).map_or(1.0, |v| db_to_gain(v.gain));
            if p.take.is_none() {
                self.tone(source, v, start + i as i64 * 977, &mut one)?;
            } else {
                let src = p.from + (start - p.out);
                match self.voice(source, v)? {
                    Some(r) => r.read(src - shift, &mut one)?,
                    None => one.fill(0.0),
                }
                self.hush(&scene, take, t as u8, source, v, src, &mut one)?;
            }
            for (a, x) in all.iter_mut().zip(&one) {
                *a += x * gain;
            }
        }
        let last = scene.plan.pieces.len() - 1;
        for (k, x) in all.iter().enumerate() {
            let pos = start + k as i64;
            let mut g = 1.0;
            if fin > 0 && pos < p.out + fin {
                g = cross((pos - (p.out - fin)) as f32 / p.fade as f32, p.alike).1;
            } else if i == 0 {
                g = ((pos - p.out) as f32 / (20 * MS) as f32).min(1.0);
            }
            if let Some(nx) = next
                && pos >= nx.out - fout
                && fout > 0
            {
                g *= cross((pos - (nx.out - fout)) as f32 / nx.fade as f32, nx.alike).0;
            } else if i == last {
                g *= ((p.end() - pos) as f32 / (60 * MS) as f32).min(1.0);
            }
            out[(pos - at) as usize] += x * g;
        }
        self.tmp = one;
        Ok(())
    }

    /// Replaces hushed words with the sound of the room.
    #[expect(clippy::too_many_arguments, reason = "one call, all of it needed")]
    fn hush(&mut self, scene: &Scene, take: usize, track: u8, source: &str, v: u8, src: i64, x: &mut [f32]) -> io::Result<()> {
        const F: i64 = 10 * MS;
        let end = src + x.len() as i64;
        let h = &scene.plan.hushes;
        let first = h.partition_point(|h| (h.take, h.track, h.to + F) <= (take, track, src));
        for h in h[first..].iter().take_while(|h| h.take == take && h.track == track && h.from - F < end) {
            let (a, b) = ((h.from - F).max(src), (h.to + F).min(end));
            if b <= a {
                continue;
            }
            let mut quiet = vec![0f32; (b - a) as usize];
            self.tone(source, v, a, &mut quiet)?;
            for (k, q) in quiet.iter().enumerate() {
                let p = a + k as i64;
                let into = ((p - (h.from - F)) as f32 / F as f32).min((h.to + F - p) as f32 / F as f32).clamp(0.0, 1.0);
                let (keep, put) = cross(into, 0.0);
                let o = &mut x[(p - src) as usize];
                *o = *o * keep + q * put;
            }
        }
        Ok(())
    }

    /// Fills `out` with stereo frames starting `at` samples into the programme.
    /// This is the sound before the final loudness and limiter.
    pub fn render(&mut self, at: i64, out: &mut [[f32; 2]]) -> io::Result<()> {
        let n = out.len() as i64;
        let mut speech = vec![0f32; out.len()];
        let scene = self.scene.clone();
        let first = scene.plan.pieces.partition_point(|p| p.end() + 40 * MS <= at);
        for (i, p) in scene.plan.pieces.iter().enumerate().skip(first) {
            if p.out - 40 * MS >= at + n {
                break;
            }
            self.piece(i, at, &mut speech)?;
        }
        for (o, s) in out.iter_mut().zip(&speech) {
            *o = [*s, *s];
        }
        for (c, start) in &scene.clips {
            let (a, b) = ((*start).max(at), (start + c.len_ms * MS).min(at + n));
            if b <= a {
                continue;
            }
            if !self.music.contains_key(&c.source) {
                let Some(s) = scene.sources.get(&c.source) else { continue };
                self.music.insert(c.source.clone(), WavReader::open(&s.path)?);
            }
            let Some(r) = self.music.get_mut(&c.source) else { continue };
            let ch = r.channels();
            let v = r.read_vec(a - start + c.offset_ms * MS, (b - a) as usize)?;
            let (mut g0, mut step) = (0f32, 0f32);
            for (k, f) in v.chunks_exact(ch).enumerate() {
                // Volume is worked out every millisecond and glides in between.
                if k % 48 == 0 {
                    let gain = |p: i64| clip_gain(c, (p - start) as f32 / MS as f32) * if c.duck > 0.0 { duck_gain(&scene.plan.speech, p, c.duck) } else { 1.0 };
                    g0 = gain(a + k as i64);
                    step = (gain(a + k as i64 + 48) - g0) / 48.0;
                }
                let g = g0 + step * (k % 48) as f32;
                let o = &mut out[(a - at) as usize + k];
                o[0] += f[0] * g;
                o[1] += f[ch - 1] * g;
            }
        }
        Ok(())
    }
}

/// Finds the stretch that sounds most like an empty room: quiet, steady, and
/// not digital silence.
pub fn find_tone(path: &Path) -> io::Result<(i64, i64)> {
    const STEP: usize = RATE as usize / 20; // 50 ms
    let mut r = WavReader::open(path)?;
    let mut db: Vec<f32> = Vec::new();
    let mut at = 0i64;
    while at < r.len() as i64 {
        let v = r.read_mono(at, STEP * 200)?;
        db.extend(v.as_chunks::<STEP>().0.iter().map(|c| 10.0 * (c.iter().map(|x| x * x).sum::<f32>() / STEP as f32).max(1e-12).log10()));
        at += v.len() as i64;
    }
    let mut best = (0i64, 0i64);
    // The longest window that fits, from 2 seconds down to 0.2.
    for w in [40usize, 24, 16, 10, 6, 4] {
        if db.len() < w {
            continue;
        }
        let score = |k: usize| {
            let s = &db[k..k + w];
            let (hi, lo) = s.iter().fold((-200f32, 200f32), |(h, l), x| (h.max(*x), l.min(*x)));
            if lo < -100.0 { 500.0 } else { hi + (hi - lo) * 0.5 }
        };
        let Some((k, s)) = (0..=db.len() - w).map(|k| (k, score(k))).min_by(|a, b| a.1.total_cmp(&b.1)) else { continue };
        let mut sorted: Vec<f32> = db.iter().copied().filter(|x| *x > -100.0).collect();
        sorted.sort_by(f32::total_cmp);
        let floor = sorted.get(sorted.len() / 50).copied().unwrap_or(-60.0);
        if s < floor + 9.0 {
            best = ((k * STEP) as i64, (w * STEP) as i64);
            break;
        }
    }
    Ok(best)
}
