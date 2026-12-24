// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The open project: its edit, the plan made from it, and what is playing.
use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use serde::Serialize;

use super::{App, AppEvent, lock, remove_dir};
use crate::core::audio::RATE;
use crate::core::audio::wav::WavReader;
use crate::core::dsp::chain::Profile;
use crate::core::dsp::loudness::Loudness;
use crate::core::edit::doc::{Chapter, Clip, Cut, Doc, Material, Run, Take, Word};
use crate::core::edit::plan::{MS, plan};
use crate::core::render::mixer::{Scene, Seams, SourceInfo, TakePeek};
use crate::db::{ProjectRow, Source, check_id};
use crate::error::{AppError, Result};

pub struct Open {
    pub id: String,
    /// Goes up whenever the app, not the window, changes the edit.
    pub rev: u64,
    pub doc: Doc,
    pub material: Arc<Material>,
    pub sources: HashMap<String, SourceInfo>,
    pub scene: Arc<Scene>,
    pub seams: Arc<Seams>,
    /// The loudness before the final gain, and which edit it belongs to.
    pub loud: Option<(Loudness, u64)>,
    pub print: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectData {
    pub row: ProjectRow,
    pub rev: u64,
    pub doc: Doc,
    pub takes: Vec<Take>,
    pub words: Vec<Word>,
    pub sources: Vec<Source>,
    pub view: serde_json::Value,
}

/// A number that changes when the sound of the programme may have.
pub fn fingerprint(doc: &Doc) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    let d = Doc { text: BTreeMap::new(), chapters: vec![], notes: Default::default(), ..doc.clone() };
    serde_json::to_string(&d).unwrap_or_default().hash(&mut h);
    h.finish()
}

/// Gain for the programme and how far the ceiling lets it go.
pub fn master_gain(doc: &Doc, l: Option<&Loudness>) -> f32 {
    match l.and_then(|l| l.integrated) {
        Some(i) => (doc.master.target - i as f32).clamp(-30.0, 30.0),
        // Voices are levelled to about -20 LUFS, so this is close until measured.
        None => (doc.master.target + 19.0).clamp(-12.0, 9.0),
    }
}

impl App {
    pub fn info(&self, project: &str, s: &Source) -> (String, SourceInfo) {
        let i = SourceInfo { path: self.audio_path(project, &s.id), profile: Arc::new(s.profile.clone()), tone: (s.tone_from, s.tone_len) };
        (s.id.clone(), i)
    }

    /// Works out what every edit means in sound.
    pub fn scene(&self, memo: Arc<Seams>, doc: &Doc, m: &Material, sources: &HashMap<String, SourceInfo>) -> Scene {
        let m = &*m.trimmed(doc);
        let p = {
            let mut peek = TakePeek::new(sources, m, memo);
            plan(doc, m, &mut peek)
        };
        let mut scene = Scene::new(doc, m, sources.clone(), p);
        scene.shared = self.shared_profiles(doc, m, sources);
        scene
    }

    /// Two people on one track each get their own loudness, measured over
    /// their own words only.
    fn shared_profiles(&self, doc: &Doc, m: &Material, sources: &HashMap<String, SourceInfo>) -> HashMap<(String, u8), Arc<Profile>> {
        let mut out = HashMap::new();
        if doc.said.is_empty() {
            return out;
        }
        let who = doc.speakers(m);
        for t in &m.takes {
            for (k, track) in t.tracks.iter().enumerate() {
                let mut by: BTreeMap<u8, Vec<(i64, i64)>> = BTreeMap::new();
                for w in t.base..t.base + t.count {
                    let x = &m.words[w as usize];
                    if usize::from(x.v) == k {
                        by.entry(who[w as usize]).or_default().push((x.s - track.offset_ms, x.e - track.offset_ms));
                    }
                }
                let Some(s) = sources.get(&track.source).filter(|_| by.len() > 1) else { continue };
                for (v, spans) in by {
                    let mut h = std::hash::DefaultHasher::new();
                    (&track.source, &spans).hash(&mut h);
                    let key = h.finish();
                    if let Some(p) = lock(&self.shared).get(&key) {
                        out.insert((track.source.clone(), v), p.clone());
                        continue;
                    }
                    let Ok(mut r) = WavReader::open(&s.path) else { continue };
                    let pieces: Vec<Vec<f32>> = spans.iter().filter_map(|(a, b)| r.read_mono(a * MS, ((b - a).max(0) * MS) as usize).ok()).collect();
                    let all: Vec<f32> = pieces.concat();
                    let step = RATE as usize / 2;
                    let mut p = Profile::measure(|i| all.chunks(step).nth(i).map(<[f32]>::to_vec));
                    p.ride.clone_from(&s.profile.ride);
                    p.noise.clone_from(&s.profile.noise);
                    let p = Arc::new(p);
                    lock(&self.shared).insert(key, p.clone());
                    out.insert((track.source.clone(), v), p);
                }
            }
        }
        out
    }

    pub fn load(&self, id: &str) -> Result<ProjectData> {
        check_id(id)?;
        let row = self.db.projects()?.into_iter().find(|p| p.id == id).ok_or_else(|| AppError::not_found("project"))?;
        let material = self.db.material(id)?;
        let doc = self.db.doc(id)?.check(&material)?;
        let list = self.db.sources(id)?;
        let sources: HashMap<_, _> = list.iter().map(|s| self.info(id, s)).collect();
        let seams = Arc::new(Seams::default());
        let scene = Arc::new(self.scene(seams.clone(), &doc, &material, &sources));
        let data = ProjectData {
            row,
            rev: 0,
            doc: doc.clone(),
            takes: material.takes.clone(),
            words: material.words.clone(),
            sources: list,
            view: self.db.view(id)?,
        };
        let mut slot = lock(&self.open);
        let same = slot.as_ref().filter(|o| o.id == id);
        let rev = same.map_or(1, |o| o.rev + 1);
        let print = fingerprint(&doc);
        let loud = same.and_then(|o| o.loud).filter(|l| l.1 == print);
        if same.is_none() {
            self.player.pause();
        }
        self.player.scene(scene.clone());
        self.player.gain(master_gain(&doc, loud.map(|l| l.0).as_ref()), doc.master.ceiling);
        *slot = Some(Open { id: id.into(), rev, doc, material: Arc::new(material), sources, scene, seams, loud, print });
        drop(slot);
        self.db.touch_project(id)?;
        Ok(ProjectData { rev, ..data })
    }

    pub fn close_project(&self) {
        self.player.pause();
        *lock(&self.open) = None;
    }

    pub fn with_open<T>(&self, id: &str, f: impl FnOnce(&mut Open) -> Result<T>) -> Result<T> {
        let mut o = lock(&self.open);
        f(o.as_mut().filter(|o| o.id == id).ok_or_else(|| AppError::not_found("project"))?)
    }

    /// Saves an edit and returns the new timing.
    pub fn save(&self, id: &str, rev: u64, doc: Doc) -> Result<Vec<u8>> {
        self.with_open(id, |o| {
            if o.rev != rev {
                return Err(AppError::new("stale", "The project changed in the meantime.", "It has been loaded again. Repeat the last edit if it is missing."));
            }
            let doc = doc.check(&o.material)?;
            let print = fingerprint(&doc);
            if print != o.print {
                o.scene = Arc::new(self.scene(o.seams.clone(), &doc, &o.material, &o.sources));
                self.player.scene(o.scene.clone());
            }
            self.db.save_doc(id, &doc, o.scene.len() / MS)?;
            // A version every five minutes of work.
            if crate::db::now() - self.db.last_auto_version(id)? > 5 * 60_000 {
                self.db.add_version(id, "Autosave", true)?;
            }
            // The old measurement is still the best guess until the next one.
            self.player.gain(master_gain(&doc, o.loud.map(|l| l.0).as_ref()), doc.master.ceiling);
            o.doc = doc;
            o.print = print;
            Ok(timing(&o.scene, o.material.words.len()))
        })
    }

    /// Replaces the whole edit, as when an old version is restored.
    pub fn replace_doc(&self, id: &str, doc: &Doc) -> Result<()> {
        let m = self.db.material(id)?;
        let doc = doc.clone().check(&m)?;
        let len = self.db.projects()?.iter().find(|p| p.id == id).map_or(0, |p| p.length_ms);
        self.db.save_doc(id, &doc, len)?;
        self.events.send(AppEvent::Reload { project: id.into(), message: None });
        Ok(())
    }

    pub fn delete_project(&self, id: &str) -> Result<()> {
        check_id(id)?;
        self.cancel_project(id);
        if lock(&self.open).as_ref().is_some_and(|o| o.id == id) {
            self.close_project();
        }
        self.db.delete_project(id)?;
        remove_dir(&self.project_dir(id))
    }

    /// The next episode of the same show: voices with their sound, music at the
    /// start and the end, loudness and show notes stay; the talk itself goes.
    pub fn next_episode(&self, id: &str, name: &str) -> Result<String> {
        check_id(id)?;
        let (m, old) = (self.db.material(id)?, self.db.doc(id)?);
        let sources = self.db.sources(id)?;
        let doc = old.check(&m)?;
        let list: HashMap<_, _> = sources.iter().map(|s| self.info(id, s)).collect();
        let scene = self.scene(Arc::default(), &doc, &m, &list);
        let end = scene.plan.speech.last().map_or(0, |s| s.1) / MS;
        let mut next = Doc { voices: doc.voices, lead_ms: doc.lead_ms, tail_ms: doc.tail_ms, master: doc.master, ..Doc::default() };
        next.notes.show = doc.notes.show;
        next.notes.links = doc.notes.links;
        next.chapters = doc.chapters.into_iter().filter(|c| c.word.is_none()).take(1).collect();
        for (c, at) in &scene.clips {
            let at = at / MS;
            // What plays in the middle belongs to that episode only.
            if c.word.is_none() && !c.at_end {
                next.music.push(c.clone());
            } else if c.at_end || at + c.len_ms >= end {
                next.music.push(Clip { word: None, at_end: true, shift_ms: at - end, ..c.clone() });
            }
        }
        let used: Vec<_> = sources.into_iter().filter(|s| next.music.iter().any(|c| c.source == s.id)).collect();
        self.rebuild(name, &next, &Material::default(), used, |from, to| {
            std::fs::copy(self.audio_path(id, from), to)?;
            Ok(())
        })
    }

    pub fn duplicate_project(&self, id: &str) -> Result<String> {
        check_id(id)?;
        let name = format!("{} copy", self.db.name(id)?);
        let m = self.db.material(id)?;
        self.rebuild(&name, &self.db.doc(id)?, &m, self.db.sources(id)?, |from, to| {
            std::fs::copy(self.audio_path(id, from), to)?;
            Ok(())
        })
    }
}

/// Word and join times for the window, packed as 32-bit integers:
/// length, joins, words, pieces, clips; then the joins; a start and an end for
/// every word (-1 when it is cut); take, from, length and out for each piece;
/// the start of each music clip; and for each join its time, the words on both
/// sides, how likely it is to be heard, the reasons as bits and whether
/// somebody approved it.
pub fn timing(s: &Scene, words: usize) -> Vec<u8> {
    let p = &s.plan;
    let mut v: Vec<i32> = Vec::with_capacity(6 + p.splices.len() * 6 + p.joins.len() + words * 2 + p.pieces.len() * 4);
    v.extend([(s.len() / MS) as i32, p.joins.len() as i32, words as i32, p.pieces.len() as i32, s.starts.len() as i32, p.splices.len() as i32]);
    v.extend(p.joins.iter().map(|j| *j as i32));
    for w in 0..words as u32 {
        let (a, b) = p.words.get(&w).copied().unwrap_or((-1, -1));
        v.extend([a as i32, b as i32]);
    }
    for x in &p.pieces {
        v.extend([x.take.map_or(-1, |t| t as i32), (x.from / MS) as i32, (x.len / MS) as i32, (x.out / MS) as i32]);
    }
    v.extend(s.starts.iter().map(|at| *at as i32));
    for x in &p.splices {
        let why = x.why.iter().fold(0, |b, w| b | 1 << *w as i32);
        v.extend([x.at_ms as i32, x.left as i32, x.right as i32, i32::from(x.risk), why, i32::from(x.ok)]);
    }
    v.into_iter().flat_map(i32::to_le_bytes).collect()
}

/// Puts a new take on the tape after `word`, or at the end.
pub fn lay(tape: &mut Vec<Run>, take: &Take, after: Option<u32>) {
    if take.count == 0 {
        return;
    }
    let new = Run { a: take.base, b: take.base + take.count, cut: None };
    let at = after.and_then(|w| tape.iter().position(|r| r.a <= w && w < r.b).map(|i| (i, w)));
    match at {
        Some((i, w)) => {
            let r = tape[i];
            tape[i].b = w + 1;
            tape.insert(i + 1, new);
            if w + 1 < r.b {
                tape.insert(i + 2, Run { a: w + 1, ..r });
            }
        }
        None => tape.push(new),
    }
}

/// Swaps a take's old words for freshly heard ones and carries over what was
/// decided about the old ones: cuts, order, music, chapters and voices.
pub fn swap(doc: &mut Doc, m: &Material, old: &Take, new: &Take, words: &[Word]) {
    let of_old = |w: u32| (old.base..old.base + old.count).contains(&w);
    let time = |w: u32| m.words.get(w as usize).map_or(0, |x| (x.s + x.e) / 2);
    let nearest = |w: u32| -> u32 {
        let t = m.words.get(w as usize).map_or(0, |x| x.s);
        let i = words.partition_point(|x| x.s + 40 < t).min(words.len().saturating_sub(1));
        new.base + i as u32
    };
    // Which stretch of the old order each new word falls into.
    let mut slots: Vec<(usize, i64, i64)> = Vec::new();
    for (i, r) in doc.tape.iter().enumerate() {
        if of_old(r.a) {
            for w in r.a..r.b {
                let x = &m.words[w as usize];
                slots.push((i, x.s, x.e));
            }
        }
    }
    let mut fill: BTreeMap<usize, Vec<Run>> = BTreeMap::new();
    for (k, x) in words.iter().enumerate() {
        let mid = (x.s + x.e) / 2;
        let slot = slots.iter().min_by_key(|(_, s, e)| if mid < *s { s - mid } else { (mid - e).max(0) }).map_or(0, |s| s.0);
        let w = new.base + k as u32;
        let cut: Option<Cut> = doc.tape.get(slot).and_then(|r| r.cut);
        let list = fill.entry(slot).or_default();
        match list.last_mut() {
            Some(l) if l.b == w => l.b += 1,
            _ => list.push(Run { a: w, b: w + 1, cut }),
        }
    }
    let had = doc.tape.iter().any(|r| of_old(r.a));
    let mut tape = Vec::new();
    for (i, r) in doc.tape.iter().enumerate() {
        if of_old(r.a) {
            tape.extend(fill.remove(&i).unwrap_or_default());
        } else {
            tape.push(*r);
        }
    }
    if !had {
        lay(&mut tape, new, None);
    }
    doc.tape = tape;
    if !words.is_empty() {
        let fix = |w: &mut Option<u32>| *w = w.map(|w| if of_old(w) { nearest(w) } else { w });
        doc.music.iter_mut().for_each(|c: &mut Clip| fix(&mut c.word));
        doc.chapters.iter_mut().for_each(|c: &mut Chapter| fix(&mut c.word));
        let end = |w: u32| words.partition_point(|x| x.s < time(w)) as u32 + new.base;
        for s in &mut doc.said {
            if of_old(s.a) {
                (s.a, s.b) = (nearest(s.a), end(s.b - 1).max(nearest(s.a) + 1));
            }
        }
    }
    doc.pauses.retain(|w, _| !of_old(*w));
    doc.text.retain(|w, _| !of_old(*w));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(t: &str, s: i64, e: i64) -> Word {
        Word { t: t.into(), s, e, p: 1.0, v: 0, d: [0.0; 2] }
    }
    fn take(base: u32, count: u32) -> Take {
        Take { id: String::new(), name: String::new(), base, count, len_ms: 9000, tracks: vec![], transcribed: true }
    }

    #[test]
    fn a_take_can_land_inside_a_run() {
        let mut t = vec![Run { a: 0, b: 5, cut: None }];
        lay(&mut t, &take(5, 2), Some(2));
        assert_eq!(t.iter().map(|r| (r.a, r.b)).collect::<Vec<_>>(), [(0, 3), (5, 7), (3, 5)]);
        lay(&mut t, &take(7, 1), None);
        assert_eq!(t.last().unwrap().a, 7);
    }

    #[test]
    fn a_transcript_keeps_the_cuts_made_before_it() {
        // Three stretches of sound; the middle one was cut and the last moved first.
        let m = Material { takes: vec![take(0, 3)], words: vec![w("", 0, 1000), w("", 2000, 3000), w("", 4000, 5000)] };
        let mut d = Doc { tape: vec![Run { a: 2, b: 3, cut: None }, Run { a: 0, b: 1, cut: None }, Run { a: 1, b: 2, cut: Some(Cut::Hand) }], ..Doc::default() };
        d.chapters.push(Chapter { id: "c".into(), word: Some(2), title: "End".into() });
        let heard = [w("one", 100, 400), w("two", 500, 900), w("gone", 2100, 2900), w("three", 4100, 4400), w("four", 4500, 4900)];
        swap(&mut d, &m, &take(0, 3), &take(3, 5), &heard);
        assert_eq!(d.tape, [Run { a: 6, b: 8, cut: None }, Run { a: 3, b: 5, cut: None }, Run { a: 5, b: 6, cut: Some(Cut::Hand) }]);
        assert_eq!(d.chapters[0].word, Some(6));
    }
}
