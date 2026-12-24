// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The project document. It never holds sound, only decisions about it, so
//! every edit can be undone and no recording is ever changed.
use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::core::dsp::chain::Clean;
use crate::error::{AppError, Result};

/// A word, or a stretch of sound that is not a word (then `t` is empty).
/// Times are milliseconds from the start of its take.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub t: String,
    pub s: i64,
    pub e: i64,
    #[serde(default = "one")]
    pub p: f32,
    /// Which of the take's tracks it was said on.
    #[serde(default)]
    pub v: u8,
    /// Chance that the start and the end lie somewhere else.
    #[serde(default)]
    pub d: [f32; 2],
}

fn one() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TakeTrack {
    pub source: String,
    /// The voice it belongs to unless some words were given to another one.
    pub voice: String,
    /// Moves this track against the others in the take.
    pub offset_ms: i64,
}

/// Recordings made at the same moment, one track a person.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Take {
    pub id: String,
    pub name: String,
    /// Its words are `base..base + count` in the project's word list. Words are
    /// only ever added at the end, so these numbers never change meaning.
    pub base: u32,
    pub count: u32,
    pub len_ms: i64,
    pub tracks: Vec<TakeTrack>,
    /// False while its "words" are only stretches of sound.
    pub transcribed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Cut {
    Hand,
    Filler,
    Repeat,
}

/// Words `a..b`, in the order they play. Cut runs stay in place so that they
/// can be brought back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub a: u32,
    pub b: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<Cut>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Voice {
    pub id: String,
    pub name: String,
    pub colour: u8,
    pub gain: f32,
    pub mute: bool,
    pub solo: bool,
    pub clean: Clean,
}

/// A stretch of words given to another voice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Said {
    pub a: u32,
    pub b: u32,
    pub voice: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    /// Milliseconds from the start of the clip.
    pub at: i64,
    pub db: f32,
}

/// Music or any other sound laid under the speech.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub id: String,
    pub source: String,
    pub name: String,
    pub lane: u8,
    /// The word it moves with. None counts from the start of the programme.
    pub word: Option<u32>,
    /// Counts from where the speech ends instead, so it stays at the end.
    #[serde(default)]
    pub at_end: bool,
    pub shift_ms: i64,
    /// Where in the sound file it starts.
    pub offset_ms: i64,
    pub len_ms: i64,
    pub gain: f32,
    pub fade_in: i64,
    pub fade_out: i64,
    /// Decibels to turn down while somebody speaks. 0 is off.
    pub duck: f32,
    #[serde(default)]
    pub curve: Vec<Point>,
    #[serde(default)]
    pub mute: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub id: String,
    pub word: Option<u32>,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Master {
    /// LUFS.
    pub target: f32,
    /// dBTP.
    pub ceiling: f32,
}

impl Default for Master {
    fn default() -> Self {
        Self { target: -16.0, ceiling: -1.0 }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Notes {
    pub title: String,
    pub show: String,
    pub summary: String,
    pub links: String,
}

/// What a person decided about the join after a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    /// The word on the other side. Another neighbour is another join.
    pub to: u32,
    /// Which of the possible places was chosen; 0 is the app's own.
    #[serde(default)]
    pub alt: u8,
    /// Somebody listened and was happy.
    #[serde(default)]
    pub ok: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Doc {
    pub tape: Vec<Run>,
    /// Pause after a word, in milliseconds, where it was changed by hand.
    pub pauses: BTreeMap<u32, i64>,
    /// Word edges moved by hand: milliseconds added to the start and end.
    pub edges: BTreeMap<u32, (i64, i64)>,
    /// Joins somebody listened to or changed, by the word before them.
    pub seams: BTreeMap<u32, Pick>,
    /// Corrected spelling. The sound is not touched.
    pub text: BTreeMap<u32, String>,
    pub said: Vec<Said>,
    pub voices: Vec<Voice>,
    pub music: Vec<Clip>,
    pub chapters: Vec<Chapter>,
    /// Time before the first word and after the last one.
    pub lead_ms: i64,
    pub tail_ms: i64,
    pub master: Master,
    pub notes: Notes,
}

/// Everything the document points at.
#[derive(Debug, Clone, Default)]
pub struct Material {
    pub takes: Vec<Take>,
    pub words: Vec<Word>,
}

impl Material {
    /// The words with the edges somebody moved by hand.
    pub fn trimmed(&self, doc: &Doc) -> std::borrow::Cow<'_, Self> {
        if doc.edges.is_empty() {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut m = self.clone();
        for (w, (a, b)) in &doc.edges {
            if let Some(x) = m.words.get_mut(*w as usize) {
                x.s = (x.s + a).max(0);
                x.e = (x.e + b).max(x.s + 10);
            }
        }
        std::borrow::Cow::Owned(m)
    }

    pub fn take_of(&self, word: u32) -> Option<usize> {
        let i = self.takes.partition_point(|t| t.base + t.count <= word);
        self.takes.get(i).filter(|t| t.base <= word).map(|_| i)
    }
}

pub const LONGEST_PAUSE: i64 = 30_000;

impl Doc {
    /// Checks a document that came from the window or from disk.
    pub fn check(mut self, m: &Material) -> Result<Self> {
        let bad = || AppError::new("document", "That change does not fit this project.", "Undo it, or reopen the project. Your last saved edit is kept.");
        let n = m.words.len() as u32;
        let mut seen = vec![false; m.words.len()];
        for r in &self.tape {
            if r.a >= r.b || r.b > n {
                return Err(bad());
            }
            for w in r.a..r.b {
                if std::mem::replace(&mut seen[w as usize], true) {
                    return Err(bad()); // the same word twice
                }
            }
        }
        let ids: Vec<String> = self.voices.iter().map(|v| v.id.clone()).collect();
        if m.takes.iter().flat_map(|t| &t.tracks).any(|t| !ids.contains(&t.voice)) {
            return Err(bad());
        }
        self.pauses.retain(|w, _| *w < n);
        self.pauses.values_mut().for_each(|p| *p = (*p).clamp(0, LONGEST_PAUSE));
        self.edges.retain(|w, _| *w < n);
        self.seams.retain(|w, p| *w < n && p.to < n && p.alt < 12);
        self.edges.values_mut().for_each(|e| *e = (e.0.clamp(-500, 500), e.1.clamp(-500, 500)));
        self.text.retain(|w, t| *w < n && t.len() < 400);
        self.said.retain(|s| s.a < s.b && s.b <= n && ids.contains(&s.voice));
        self.said.sort_by_key(|s| s.a);
        let finite = |x: &mut f32, lo: f32, hi: f32| *x = if x.is_finite() { x.clamp(lo, hi) } else { 0.0 };
        for v in &mut self.voices {
            finite(&mut v.gain, -40.0, 24.0);
            v.clean = std::mem::take(&mut v.clean).tidy();
        }
        for c in &mut self.music {
            finite(&mut c.gain, -60.0, 24.0);
            finite(&mut c.duck, 0.0, 40.0);
            c.offset_ms = c.offset_ms.max(0);
            c.len_ms = c.len_ms.clamp(20, 12 * 3_600_000);
            c.fade_in = c.fade_in.clamp(0, c.len_ms);
            c.fade_out = c.fade_out.clamp(0, c.len_ms - c.fade_in);
            c.word = c.word.filter(|w| *w < n);
            for p in &mut c.curve {
                finite(&mut p.db, -60.0, 12.0);
                p.at = p.at.clamp(0, c.len_ms);
            }
            c.curve.sort_by_key(|p| p.at);
        }
        self.chapters.iter_mut().for_each(|c| c.word = c.word.filter(|w| *w < n));
        self.lead_ms = self.lead_ms.clamp(0, 600_000);
        self.tail_ms = self.tail_ms.clamp(0, 600_000);
        finite(&mut self.master.target, -36.0, -8.0);
        finite(&mut self.master.ceiling, -9.0, -0.1);
        Ok(self)
    }

    pub fn word_text<'a>(&'a self, m: &'a Material, w: u32) -> &'a str {
        self.text.get(&w).map_or_else(|| m.words.get(w as usize).map_or("", |x| x.t.as_str()), String::as_str)
    }

    /// Index into `voices` for each word.
    pub fn speakers(&self, m: &Material) -> Vec<u8> {
        let at: HashMap<&str, u8> = self.voices.iter().enumerate().map(|(i, v)| (v.id.as_str(), i as u8)).collect();
        let mut out = vec![0u8; m.words.len()];
        for t in &m.takes {
            let of: Vec<u8> = t.tracks.iter().map(|k| at.get(k.voice.as_str()).copied().unwrap_or(0)).collect();
            for w in t.base..t.base + t.count {
                if let (Some(o), Some(x)) = (out.get_mut(w as usize), m.words.get(w as usize)) {
                    *o = of.get(usize::from(x.v)).copied().unwrap_or(0);
                }
            }
        }
        for s in &self.said {
            if let Some(v) = at.get(s.voice.as_str()) {
                for o in &mut out[s.a as usize..s.b as usize] {
                    *o = *v;
                }
            }
        }
        out
    }

    pub fn kept(&self) -> impl Iterator<Item = u32> + '_ {
        self.tape.iter().filter(|r| r.cut.is_none()).flat_map(|r| r.a..r.b)
    }
}
