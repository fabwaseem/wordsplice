// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Background transcription and speech models.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::settings::Settings;
use super::{ingest, App, AppEvent, JobKind, Ticket, lock, project};
use crate::core::edit::doc::{Take, Word};
use crate::core::models::{self, Model};
use crate::core::speech::engine::{Engine, Options};
use crate::core::speech::{align, listen};
use crate::db::{check_id, new_id};
use crate::error::{AppError, Result};

impl App {
    pub fn settings(&self) -> Result<Settings> {
        Ok(self.db.setting("app")?.unwrap_or_default())
    }

    /// The best installed model for a language, or the one that was chosen.
    pub fn model_for(&self, s: &Settings) -> Option<&'static Model> {
        let dir = self.models_dir();
        let fits = |m: &&'static Model| models::installed(&dir, m) && (s.language == "en" || !m.english_only);
        if let Ok(m) = models::find(&s.model)
            && fits(&m)
        {
            return Some(m);
        }
        ["small.en", "small", "large-v3-turbo", "base.en", "base"].iter().filter_map(|id| models::find(id).ok()).find(fits)
    }

    /// Takes that wait for a speech model, as project and take.
    fn waiting(&self) -> Result<Vec<(String, String)>> {
        Ok(self.db.setting("waiting")?.unwrap_or_default())
    }

    pub fn transcribe_when_ready(self: &Arc<Self>, project: &str, take: &str) -> Result<()> {
        if self.model_for(&self.settings()?).is_some() {
            return self.transcribe(project, take);
        }
        let mut w = self.waiting()?;
        w.push((project.into(), take.into()));
        self.db.set_setting("waiting", &w)
    }

    /// Call after anything that can make a model available.
    pub fn transcribe_waiting(self: &Arc<Self>) -> Result<()> {
        if self.model_for(&self.settings()?).is_none() {
            return Ok(());
        }
        for (p, t) in self.waiting()? {
            if self.db.material(&p).is_ok_and(|m| m.takes.iter().any(|x| x.id == t && !x.transcribed)) {
                self.transcribe(&p, &t)?;
            }
        }
        self.db.set_setting("waiting", &Vec::<String>::new())
    }

    pub fn transcribe(self: &Arc<Self>, project: &str, take: &str) -> Result<()> {
        check_id(project)?;
        let s = self.settings()?;
        let model = self.model_for(&s).ok_or_else(|| {
            AppError::new("no_model", "Turning speech into words needs a speech model.", "Download one in Settings, Speech. You can play and cut the recording in the meantime.")
        })?;
        let m = self.db.material(project)?;
        let old = m.takes.iter().find(|t| t.id == take).cloned().ok_or_else(|| AppError::not_found("recording"))?;
        if lock(&self.jobs).iter().any(|(j, _)| j.kind == JobKind::Transcribe && j.project == project && j.label == old.name) {
            return Ok(());
        }
        // Remembered, so an interrupted transcription starts again.
        let mut w = self.waiting()?;
        w.push((project.into(), take.into()));
        self.db.set_setting("waiting", &w)?;
        let ticket = self.ticket(project, JobKind::Transcribe, old.name.clone());
        let project = project.to_owned();
        self.spawn("transcribe", move |app| {
            let _one = app.engine.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let done = app.hear(&project, &old, model, &s, &ticket);
            let left: Vec<_> = app.waiting()?.into_iter().filter(|(_, t)| *t != old.id).collect();
            app.db.set_setting("waiting", &left)?;
            let words = done?;
            if words.is_empty() {
                return Err(AppError::new("no_words", "No words were found in this recording.", "Check that it is the right file and that the language in Settings, Speech is right. You can still cut it by its waveform."));
            }
            app.adopt(&project, &old, words)?;
            drop(ticket);
            Ok(())
        });
        Ok(())
    }

    fn hear(&self, project: &str, take: &Take, model: &'static Model, s: &Settings, ticket: &Ticket) -> Result<Vec<Word>> {
        let mut engine = Engine::load(&models::path(&self.models_dir(), model), model.family)?;
        let cores = std::thread::available_parallelism().map_or(4, usize::from);
        // Asking for the ums makes the model write them down instead of
        // tidying them away.
        let names = s.names.split([',', '\n']).map(str::trim).filter(|n| !n.is_empty()).collect::<Vec<_>>().join(", ");
        let mut prompt = String::new();
        if s.language == "en" {
            prompt.push_str("Um, so, uh, I was, I was like, you know, hmm, er, it's, uh, it's fine.");
        }
        if !names.is_empty() {
            prompt.push_str(" Names: ");
            prompt.extend(names.chars().take(500));
            prompt.push('.');
        }
        let opt = Options { language: (s.language != "auto").then_some(s.language.as_str()), prompt: &prompt, threads: (cores / 2).clamp(2, 8), careful: true };
        let n = take.tracks.len().max(1) as f32;
        let mut tracks: Vec<align::Track> = Vec::new();
        for (k, t) in take.tracks.iter().enumerate() {
            let (audio, spoken) = ingest::listen(&self.audio_path(project, &t.source), &ticket.cancel)?;
            let heard = listen::listen(&mut engine, &audio, &spoken, &opt, &ticket.cancel, |x| ticket.progress((k as f32 + x) / n))?;
            tracks.push(align::Track::new(&audio, heard));
        }
        if ticket.cancelled() {
            return Err(AppError::cancelled());
        }
        let mut all = align::together(tracks);
        for w in &mut all {
            let shift = take.tracks.get(usize::from(w.v)).map_or(0, |t| t.offset_ms);
            w.s += shift;
            w.e += shift;
        }
        all.retain(|w| w.s >= 0);
        all.sort_by_key(|w| (w.s, w.v));
        Ok(all)
    }

    /// Puts fresh words in place of a take's old ones, keeping its edits.
    fn adopt(&self, project: &str, old: &Take, words: Vec<Word>) -> Result<()> {
        self.db.add_version(project, "Before transcription", true)?;
        let m = self.db.material(project)?;
        let mut take = Take { id: new_id(), transcribed: true, ..old.clone() };
        self.db.add_take(project, &mut take, &words, &[], |d, t| project::swap(d, &m, old, t, &words))?;
        let n = words.iter().filter(|w| !w.t.is_empty()).count();
        self.events.send(AppEvent::Reload { project: project.into(), message: Some(format!("{n} words are on the tape.")) });
        self.events.send(AppEvent::Projects);
        Ok(())
    }

    /// Slides one microphone of a take against the others, with its words.
    /// The words need a new order, so the take is laid again with its edits.
    pub fn shift_track(&self, project: &str, take: &str, track: usize, offset_ms: i64) -> Result<()> {
        self.db.add_version(project, "Before moving a track", true)?;
        let m = self.db.material(project)?;
        let old = m.takes.iter().find(|t| t.id == take).ok_or_else(|| AppError::not_found("recording"))?;
        let by = offset_ms - old.tracks.get(track).ok_or_else(|| AppError::not_found("track"))?.offset_ms;
        let mut new = Take { id: new_id(), ..old.clone() };
        new.tracks[track].offset_ms = offset_ms;
        let mut words = m.words[old.base as usize..(old.base + old.count) as usize].to_vec();
        for w in words.iter_mut().filter(|w| usize::from(w.v) == track) {
            w.s = (w.s + by).max(0);
            w.e = (w.e + by).max(w.s + 10);
        }
        words.sort_by_key(|w| (w.s, w.v));
        self.db.add_take(project, &mut new, &words, &[], |d, t| project::swap(d, &m, old, t, &words))?;
        self.events.send(AppEvent::Reload { project: project.into(), message: None });
        Ok(())
    }

    pub fn download_model(self: &Arc<Self>, id: &str) -> Result<()> {
        let m = models::find(id)?;
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut d = lock(&self.download);
            if d.is_some() {
                return Err(AppError::new("busy", "A download is already running.", "Wait for it to finish, or stop it first."));
            }
            *d = Some((m.id.into(), cancel.clone()));
        }
        let app = self.clone();
        let tell = move |app: &App, done, state, error| app.events.send(AppEvent::Download { model: m.id.into(), done, total: m.bytes, state, error });
        tauri::async_runtime::spawn(async move {
            use super::DownloadState::{Done, Failed, Running};
            let mut last = 0;
            let from = models::partial(&app.models_dir(), m);
            tell(&app, from, Running, None);
            let r = models::download(models::SOURCE, &app.models_dir(), m, &cancel, |n| {
                if n - last > m.bytes / 400 || n == m.bytes {
                    last = n;
                    tell(&app, n, Running, None);
                }
            })
            .await;
            *lock(&app.download) = None;
            match r {
                Ok(()) => {
                    tell(&app, m.bytes, Done, None);
                    if let Err(e) = app.transcribe_waiting() {
                        app.events.problem(e);
                    }
                }
                Err(e) => tell(&app, models::partial(&app.models_dir(), m), Failed, Some(e).filter(|e| !e.is_cancelled())),
            }
        });
        Ok(())
    }

    pub fn cancel_download(&self) {
        if let Some((_, c)) = lock(&self.download).as_ref() {
            c.store(true, Ordering::SeqCst);
        }
    }
}
