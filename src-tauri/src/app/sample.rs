// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The sample episode: generated speech, not a real recording, and a tune made
//! for it. It is marked as a sample wherever it is shown.
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::ingest::new_voice;
use super::{App, AppEvent, remove_dir};
use crate::core::audio::import::Channels;
use crate::core::edit::doc::{Chapter, Clip, Cut, Doc, Notes, Run, Take, TakeTrack, Word};
use crate::core::edit::plan::MS;
use crate::db::{Source, new_id};
use crate::error::Result;

const HOST: &[u8] = include_bytes!("../../assets/sample/track0.flac");
const GUEST: &[u8] = include_bytes!("../../assets/sample/track1.flac");
const TUNE: &[u8] = include_bytes!("../../assets/sample/tune.flac");
const WORDS: &[u8] = include_bytes!("../../assets/sample/words.json");

impl App {
    /// Opens the sample if it is there, otherwise makes it.
    pub fn sample(self: &Arc<Self>) -> Result<String> {
        if let Some(p) = self.db.projects()?.into_iter().find(|p| p.sample && p.trashed.is_none()) {
            return Ok(p.id);
        }
        let id = self.db.create_project("Nora Bell fixes old radios", true, &Doc::default())?;
        match self.fill_sample(&id) {
            Ok(()) => {
                self.events.send(AppEvent::Projects);
                Ok(id)
            }
            Err(e) => {
                let _ = self.db.delete_project(&id);
                let _ = remove_dir(&self.project_dir(&id));
                Err(e)
            }
        }
    }

    fn fill_sample(&self, id: &str) -> Result<()> {
        std::fs::create_dir_all(self.project_dir(id))?;
        let bring = |bytes: &[u8], name: &str, ch: Channels| -> Result<Source> {
            let tmp = self.project_dir(id).join(format!("{name}.flac"));
            std::fs::write(&tmp, bytes)?;
            let r = self.bring(id, &tmp, &format!("{name}.flac"), ch, &AtomicBool::new(false), |_| {});
            let _ = std::fs::remove_file(&tmp);
            r
        };
        let sources = vec![bring(HOST, "Theo", Channels::Mono)?, bring(GUEST, "Nora Bell", Channels::Mono)?];
        let tune = bring(TUNE, "Small Machines theme", Channels::Stereo)?;
        let words: Vec<Word> = serde_json::from_slice(WORDS)?;
        let (theo, mut nora) = (new_voice("Theo", 0), new_voice("Nora Bell", 1));
        nora.clean.denoise = 55.0;
        nora.clean.de_ess = 25.0;
        let track = |s: &Source, v: &str| TakeTrack { source: s.id.clone(), voice: v.into(), offset_ms: 0 };
        let mut take = Take {
            id: new_id(),
            name: "Interview".into(),
            base: 0,
            count: 0,
            len_ms: sources.iter().map(|s| s.frames / MS).max().unwrap_or(0),
            tracks: vec![track(&sources[0], &theo.id), track(&sources[1], &nora.id)],
            transcribed: true,
        };
        let clip = |name: &str, word, shift_ms, len_ms, fade_in, fade_out| Clip {
            id: new_id(),
            source: tune.id.clone(),
            name: name.into(),
            lane: 0,
            word,
            at_end: false,
            shift_ms,
            offset_ms: 0,
            len_ms,
            gain: -9.0,
            fade_in,
            fade_out,
            duck: 13.0,
            curve: vec![],
            mute: false,
        };
        let chapter = |word, title: &str| Chapter { id: new_id(), word, title: title.into() };
        self.db.add_source(id, &tune)?;
        let n = words.len() as u32;
        let doc = self.db.add_take(id, &mut take, &words, &sources, |d, _| {
            d.voices = vec![theo.clone(), nora.clone()];
            // One slip is already cut, to show what a splice looks like.
            d.tape = vec![Run { a: 0, b: 80, cut: None }, Run { a: 80, b: 83, cut: Some(Cut::Repeat) }, Run { a: 83, b: n, cut: None }];
            d.lead_ms = 5200;
            d.tail_ms = 3500;
            d.music = vec![clip("Opening", None, 0, 13_000, 0, 5000), clip("Closing", Some(163), 900, 15_500, 3000, 3500)];
            d.chapters = vec![chapter(None, "Welcome"), chapter(Some(41), "The radio in the kitchen"), chapter(Some(116), "What to fix first"), chapter(Some(172), "Next week")];
            d.notes = Notes {
                title: "Nora Bell fixes old radios".into(),
                show: "Small Machines".into(),
                summary: "Nora repairs radios that other people throw away. She tells us how a silent set in her grandfather's kitchen got her started, and what to fix first if you have never fixed anything.".into(),
                links: String::new(),
            };
        })?;
        let m = self.db.material(id)?;
        let doc = doc.check(&m)?;
        let list: std::collections::HashMap<_, _> = self.db.sources(id)?.iter().map(|s| self.info(id, s)).collect();
        let len = self.scene(Default::default(), &doc, &m, &list).len() / MS;
        self.db.save_doc(id, &doc, len)?;
        self.db.add_version(id, "As it came", false)?;
        Ok(())
    }
}
