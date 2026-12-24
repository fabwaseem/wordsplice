// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Bringing sound into a project.
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use serde::{Deserialize, Serialize};

use super::{App, AppEvent, JobKind, lock, project};
use crate::core::audio::import::{self, Channels};
use crate::core::audio::resample::Resampler;
use crate::core::audio::vad::{Utterance, Vad};
use crate::core::audio::wav::WavReader;
use crate::core::audio::{RATE, SPEECH_RATE, peaks, samples_to_ms};
use crate::core::dsp::chain::{Clean, Profile};
use crate::core::edit::doc::{Clip, Doc, Take, TakeTrack, Voice, Word};
use crate::core::edit::plan::MS;
use crate::core::render::mixer::find_tone;
use crate::db::{Source, check_id, new_id};
use crate::error::{AppError, Result};

/// A file the user chose. The window only ever sees the token.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Picked {
    pub token: String,
    pub name: String,
    pub bytes: u64,
    /// The two sides hold different voices, so splitting them makes sense.
    pub two_sided: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportItem {
    pub token: String,
    pub name: String,
    pub side: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPlan {
    pub items: Vec<ImportItem>,
    /// One microphone each, recorded at the same moment.
    pub together: bool,
    pub music: bool,
    /// Lay it after this word instead of at the end.
    pub after: Option<u32>,
    /// Where music starts, ms into the programme, when no word is given.
    pub at_ms: i64,
}

impl App {
    /// Remembers files from a dialog or a drop and looks at each one briefly.
    pub fn pick(&self, paths: Vec<PathBuf>) -> Vec<Picked> {
        paths
            .into_iter()
            .filter(|p| p.is_file())
            .take(32)
            .map(|p| {
                let token = new_id();
                let known = p.extension().and_then(|e| e.to_str()).is_some_and(|e| import::EXTENSIONS.contains(&e.to_lowercase().as_str()));
                let bytes = std::fs::metadata(&p).map_or(0, |m| m.len());
                let two_sided = known && import::sides_differ(&p);
                let name = p.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                lock(&self.picked).insert(token.clone(), p);
                Picked { token, name, bytes, two_sided }
            })
            .collect()
    }

    fn path_of(&self, token: &str) -> Result<PathBuf> {
        lock(&self.picked).get(token).cloned().ok_or_else(|| AppError::not_found("file"))
    }

    /// Decodes one file into the project and measures what editing needs.
    pub fn bring(&self, project: &str, src: &Path, name: &str, channels: Channels, cancel: &AtomicBool, progress: impl FnMut(f32)) -> Result<Source> {
        std::fs::create_dir_all(self.project_dir(project))?;
        let id = new_id();
        let dst = self.audio_path(project, &id);
        let kind = if channels == Channels::Stereo { "music" } else { "voice" };
        let made = import::import(src, &dst, channels, cancel, progress).and_then(|_| self.study(project, &id, name, kind));
        if made.is_err() {
            let _ = std::fs::remove_file(&dst);
        }
        made
    }

    /// Waveform, room sound and loudness of a stored recording.
    pub fn study(&self, project: &str, id: &str, name: &str, kind: &str) -> Result<Source> {
        let path = self.audio_path(project, id);
        std::fs::write(self.peaks_path(project, id), peaks::peaks(&path)?)?;
        let r = WavReader::open(&path)?;
        let (channels, frames) = (r.channels() as u16, r.len() as i64);
        let mut s = Source { id: id.into(), name: name.into(), kind: kind.into(), channels, frames, tone_from: 0, tone_len: 0, profile: Profile::default() };
        if kind == "voice" {
            (s.tone_from, s.tone_len) = find_tone(&path)?;
            let r = std::cell::RefCell::new(r);
            let step = RATE as usize / 2;
            s.profile = Profile::measure(|i| {
                let at = i * step;
                if at as i64 >= frames {
                    return None;
                }
                r.borrow_mut().read_mono(at as i64, step.min(frames as usize - at)).ok()
            });
        }
        Ok(s)
    }

    pub fn import(self: &Arc<Self>, project: &str, plan: ImportPlan) -> Result<()> {
        check_id(project)?;
        self.db.name(project)?;
        let mut files = Vec::new();
        for i in &plan.items {
            files.push((self.path_of(&i.token)?, i.clone()));
        }
        if files.is_empty() {
            return Err(AppError::invalid("Choose at least one file."));
        }
        let id = project.to_owned();
        let label = files[0].1.name.clone();
        let ticket = self.ticket(project, JobKind::Import, if files.len() == 1 { label } else { format!("{} files", files.len()) });
        self.spawn("import", move |app| {
            let n = files.len() as f32;
            let mut made: Vec<(Source, String)> = Vec::new();
            let mut work = || -> Result<()> {
                for (k, (path, item)) in files.iter().enumerate() {
                    let ch = if plan.music { Channels::Stereo } else { item.side.map_or(Channels::Mono, Channels::Side) };
                    let file = path.file_name().map_or_else(|| item.name.clone(), |f| f.to_string_lossy().into_owned());
                    let s = app.bring(&id, path, &file, ch, &ticket.cancel, |p| ticket.progress((k as f32 + p * 0.95) / n)).map_err(|mut e| {
                        if files.len() > 1 && !e.is_cancelled() {
                            e.message = format!("{file}: {}", e.message);
                        }
                        e
                    })?;
                    made.push((s, item.name.clone()));
                }
                Ok(())
            };
            if let Err(e) = work() {
                for (s, _) in &made {
                    let _ = std::fs::remove_file(app.audio_path(&id, &s.id));
                    let _ = std::fs::remove_file(app.peaks_path(&id, &s.id));
                }
                return Err(e);
            }
            if plan.music {
                app.add_music(&id, made, plan.after, plan.at_ms)?;
            } else if plan.together {
                app.add_voices(&id, made, plan.after)?;
            } else {
                for m in made {
                    app.add_voices(&id, vec![m], plan.after)?;
                }
            }
            drop(ticket);
            app.events.send(AppEvent::Projects);
            Ok(())
        });
        Ok(())
    }

    fn add_music(&self, project: &str, made: Vec<(Source, String)>, after: Option<u32>, at_ms: i64) -> Result<()> {
        let mut doc = self.db.doc(project)?;
        for (s, name) in made {
            self.db.add_source(project, &s)?;
            let len = s.frames / MS;
            // The first lane that is free for the whole stretch.
            doc.music.push(Clip {
                id: new_id(),
                source: s.id,
                name,
                lane: (doc.music.len() % 3) as u8,
                word: after,
                at_end: false,
                shift_ms: if after.is_some() { 0 } else { at_ms.max(0) },
                offset_ms: 0,
                len_ms: len,
                gain: -8.0,
                fade_in: 500.min(len / 4),
                fade_out: 1500.min(len / 3),
                duck: 14.0,
                curve: vec![],
                mute: false,
            });
        }
        let len = self.db.projects()?.iter().find(|p| p.id == project).map_or(0, |p| p.length_ms);
        self.db.save_doc(project, &doc, len)?;
        self.events.send(AppEvent::Reload { project: project.into(), message: None });
        Ok(())
    }

    /// Adds recordings made together as one take, playable at once, and queues
    /// the transcription.
    pub fn add_voices(self: &Arc<Self>, project: &str, made: Vec<(Source, String)>, after: Option<u32>) -> Result<Take> {
        let mut words = Vec::new();
        let mut len_ms = 0;
        for (k, (s, _)) in made.iter().enumerate() {
            len_ms = len_ms.max(s.frames / MS);
            for u in listen(&self.audio_path(project, &s.id), &AtomicBool::new(false))? .1 {
                words.push(Word { t: String::new(), s: samples_to_ms(u.start, SPEECH_RATE), e: samples_to_ms(u.end, SPEECH_RATE), p: 1.0, v: k as u8, d: [0.0; 2] });
            }
        }
        if words.is_empty() {
            // Nothing that sounds like speech: keep it as one piece.
            words.push(Word { t: String::new(), s: 0, e: len_ms, p: 1.0, v: 0, d: [0.0; 2] });
        }
        words.sort_by_key(|w| (w.s, w.v));
        let old = self.db.doc(project)?;
        let mut voices: Vec<Voice> = Vec::new();
        let mut tracks = Vec::new();
        for (s, name) in &made {
            let name = if name.trim().is_empty() { "Speaker" } else { name.trim() };
            let known = old.voices.iter().find(|v| v.name.eq_ignore_ascii_case(name) && !tracks.iter().any(|t: &TakeTrack| t.voice == v.id));
            let voice = known.map(|v| v.id.clone()).unwrap_or_else(|| {
                let n = old.voices.len() + voices.len();
                let v = new_voice(name, n as u8);
                let id = v.id.clone();
                voices.push(v);
                id
            });
            tracks.push(TakeTrack { source: s.id.clone(), voice, offset_ms: 0 });
        }
        let name = made.iter().map(|m| m.0.name.as_str()).collect::<Vec<_>>().join(", ");
        let mut take = Take { id: new_id(), name, base: 0, count: 0, len_ms, tracks, transcribed: false };
        let sources: Vec<Source> = made.into_iter().map(|m| m.0).collect();
        self.db.add_take(project, &mut take, &words, &sources, |d: &mut Doc, t| {
            d.voices.extend(voices);
            project::lay(&mut d.tape, t, after);
        })?;
        self.events.send(AppEvent::Reload { project: project.into(), message: None });
        self.transcribe_when_ready(project, &take.id)?;
        Ok(take)
    }
}

pub fn new_voice(name: &str, n: u8) -> Voice {
    Voice { id: new_id(), name: name.chars().take(60).collect(), colour: n % 6, gain: 0.0, mute: false, solo: false, clean: Clean::default() }
}

/// A recording at the speech model's rate, and where somebody speaks in it.
pub fn listen(path: &Path, cancel: &AtomicBool) -> Result<(Vec<i16>, Vec<Utterance>)> {
    let mut r = WavReader::open(path)?;
    let mut rs = Resampler::new(RATE, SPEECH_RATE);
    let mut vad = Vad::default();
    let mut all = Vec::with_capacity((r.len() / 3) as usize + 16);
    let mut spoken = Vec::new();
    let mut out = Vec::new();
    let mut at = 0u64;
    loop {
        if cancel.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(AppError::cancelled());
        }
        let n = (r.len() - at).min(1 << 18) as usize;
        out.clear();
        if n == 0 {
            rs.flush(&mut out);
        } else {
            rs.push(&r.read_mono(at as i64, n)?, 0.0, &mut out);
        }
        spoken.extend(vad.push(&out));
        all.extend(out.iter().map(|x| (x.clamp(-1.0, 1.0) * 32767.0) as i16));
        at += n as u64;
        if n == 0 {
            break;
        }
    }
    spoken.extend(vad.finish());
    Ok((all, spoken))
}
