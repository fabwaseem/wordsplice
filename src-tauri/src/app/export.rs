// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Measuring and exporting the finished programme.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;

use super::project::{Open, master_gain};
use super::{App, AppEvent, JobKind, Ticket};
use crate::core::dsp::db_to_gain;
use crate::core::dsp::limiter::{DELAY, Limiter};
use crate::core::dsp::loudness::{Loudness, Meter};
use crate::core::edit::doc::{Doc, Material};
use crate::core::edit::plan::MS;
use crate::core::render::files::{self, Format, Tags};
use crate::core::render::mixer::{Mixer, Scene};
use crate::core::render::picture::{self, Fonts, Look, Size};
use crate::core::script;
use crate::error::{AppError, Result};

const CHUNK: usize = 4800;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioOptions {
    pub format: Format,
    pub kbps: u32,
    pub mono: bool,
    pub chapters: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextKind {
    Text,
    Markdown,
    Srt,
    Vtt,
    Notes,
    Chapters,
    ChaptersJson,
}

impl TextKind {
    /// What is added to the project's name, the kind of file, its extension.
    pub fn file(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Text => ("", "Text", "txt"),
            Self::Markdown => ("", "Markdown", "md"),
            Self::Srt => ("", "Subtitles", "srt"),
            Self::Vtt => ("", "Subtitles", "vtt"),
            Self::Notes => (" show notes", "Markdown", "md"),
            Self::Chapters => (" chapters", "Text", "txt"),
            Self::ChaptersJson => (" chapters", "Podcast chapters", "json"),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipOptions {
    pub from_ms: i64,
    pub to_ms: i64,
    pub size: Size,
    pub look: Look,
    pub title: String,
    pub show: String,
    pub captions: bool,
}

/// A frozen copy of the edit, so work can go on while it is exported.
#[derive(Clone)]
pub struct Shot {
    pub doc: Doc,
    pub material: Arc<Material>,
    pub scene: Arc<Scene>,
    pub print: u64,
    pub loud: Option<Loudness>,
}

impl Shot {
    pub fn of(o: &Open) -> Self {
        Self { doc: o.doc.clone(), material: o.material.clone(), scene: o.scene.clone(), print: o.print, loud: o.loud.filter(|l| l.1 == o.print).map(|l| l.0) }
    }
}

fn missed(shot: &Shot, l: &Loudness) -> Option<String> {
    let target = f64::from(shot.doc.master.target);
    l.integrated.filter(|i| (i - target).abs() > 0.5).map(|_| "The loudness target could not be reached without going over the peak limit.".to_owned())
}

pub fn no_sound() -> AppError {
    AppError::new("empty", "There is nothing to export yet.", "Import or record something first, or restore the words that were cut.")
}

/// Runs through the programme. `at` and `out` are given each finished chunk.
fn through(app: &App, scene: &Arc<Scene>, from: i64, to: i64, ticket: Option<&Ticket>, span: (f32, f32), mut f: impl FnMut(&mut [[f32; 2]]) -> Result<()>) -> Result<()> {
    let mut mixer = Mixer::new(scene.clone(), app.cache.clone());
    let mut at = from;
    let mut buf = vec![[0f32; 2]; CHUNK];
    while at < to {
        if ticket.is_some_and(Ticket::cancelled) {
            return Err(AppError::cancelled());
        }
        let n = CHUNK.min((to - at) as usize);
        buf[..n].fill([0.0; 2]);
        mixer.render(at, &mut buf[..n]).map_err(|_| AppError::new("missing_audio", "A recording in this project could not be read.", "Check that the disk with your Wordsplice data is connected, then try again."))?;
        f(&mut buf[..n])?;
        at += n as i64;
        if let Some(t) = ticket {
            t.progress(span.0 + (span.1 - span.0) * (at - from) as f32 / (to - from).max(1) as f32);
        }
    }
    Ok(())
}

/// Plain loudness of the mix, before the final gain.
pub fn measure(app: &App, scene: &Arc<Scene>, ticket: Option<&Ticket>, span: (f32, f32)) -> Result<Loudness> {
    let mut m = Meter::new(2)?;
    through(app, scene, 0, scene.len(), ticket, span, |x| m.push(x.as_flattened()))?;
    m.read()
}

/// Limits and hands on finished sound, with the limiter's delay taken out.
struct Finish<'a> {
    limiter: Limiter,
    gain: f32,
    skip: usize,
    out: &'a mut dyn FnMut(&[[f32; 2]]) -> Result<()>,
}

impl<'a> Finish<'a> {
    fn new(gain_db: f32, ceiling: f32, out: &'a mut dyn FnMut(&[[f32; 2]]) -> Result<()>) -> Self {
        Self { limiter: Limiter::new(ceiling), gain: db_to_gain(gain_db), skip: DELAY, out }
    }
    fn push(&mut self, x: &mut [[f32; 2]]) -> Result<()> {
        self.limiter.run(x, self.gain);
        let s = self.skip.min(x.len());
        self.skip -= s;
        (self.out)(&x[s..])
    }
    fn end(mut self) -> Result<()> {
        self.push(&mut vec![[0.0; 2]; DELAY])
    }
}

/// The gain that lands on the target even when the limiter takes some away.
/// Returns it with the loudness that comes out.
pub fn settle(app: &App, shot: &Shot, ticket: Option<&Ticket>, span: (f32, f32)) -> Result<(f32, Loudness)> {
    let third = (span.1 - span.0) / 3.0;
    let raw = match shot.loud {
        Some(l) => l,
        None => measure(app, &shot.scene, ticket, (span.0, span.0 + third))?,
    };
    if raw.integrated.is_none() {
        return Err(AppError::new("silent", "The programme is silent.", "Check that no voice is muted and that the right recording is on the tape."));
    }
    let mut gain = master_gain(&shot.doc, Some(&raw));
    let ceiling = shot.doc.master.ceiling;
    let mut result = raw;
    for k in 0..2 {
        // Nothing for the limiter to do: the sum is exact.
        if raw.true_peak as f32 + gain <= ceiling - 0.2 {
            let g = f64::from(gain);
            result = Loudness { integrated: raw.integrated.map(|i| i + g), range: raw.range, true_peak: raw.true_peak + g };
            break;
        }
        let mut m = Meter::new(2)?;
        let mut sink = |x: &[[f32; 2]]| m.push(x.as_flattened());
        let mut f = Finish::new(gain, ceiling, &mut sink);
        let at = span.0 + third * (k as f32 + 1.0);
        through(app, &shot.scene, 0, shot.scene.len(), ticket, (at, at + third), |x| f.push(x))?;
        f.end()?;
        result = m.read()?;
        let off = result.integrated.map_or(0.0, |i| shot.doc.master.target - i as f32);
        if off.abs() < 0.1 || k == 1 {
            break;
        }
        gain += off * 1.15;
    }
    Ok((gain, result))
}

/// Writes next to the goal and moves into place only when complete, so a
/// failed export never leaves half a file or destroys an older one.
fn safely(path: &Path, work: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let ext = path.extension().map_or_else(String::new, |e| e.to_string_lossy().into_owned());
    let tmp = path.with_extension(format!("part.{ext}"));
    let r = work(&tmp).and_then(|()| Ok(crate::platform::move_into_place(&tmp, path)?));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

pub fn tags(shot: &Shot, name: &str, chapters: bool) -> Tags {
    let n = &shot.doc.notes;
    Tags {
        title: if n.title.trim().is_empty() { name.into() } else { n.title.trim().into() },
        show: n.show.trim().into(),
        chapters: if chapters { script::chapters(&shot.doc, &shot.scene.plan) } else { vec![] },
        length_ms: shot.scene.len() / MS,
    }
}

pub fn audio(app: &App, shot: &Shot, name: &str, path: &Path, o: &AudioOptions, ticket: Option<&Ticket>) -> Result<Loudness> {
    if shot.scene.plan.pieces.is_empty() && shot.scene.clips.is_empty() {
        return Err(no_sound());
    }
    let (gain, _) = settle(app, shot, ticket, (0.0, 0.7))?;
    let mut meter = Meter::new(2)?;
    let mut last = None;
    safely(path, |tmp| {
        let mut enc = files::create(tmp, o.format, if o.mono { 1 } else { 2 }, o.kbps.clamp(64, 320))?;
        let mut sink = |x: &[[f32; 2]]| {
            meter.push(x.as_flattened())?;
            enc.write(x)
        };
        let mut f = Finish::new(gain, shot.doc.master.ceiling, &mut sink);
        through(app, &shot.scene, 0, shot.scene.len(), ticket, (0.7, 1.0), |x| f.push(x))?;
        f.end()?;
        last = Some(meter.read()?);
        enc.finish(&tags(shot, name, o.chapters))
    })?;
    last.ok_or_else(no_sound)
}

pub fn text(shot: &Shot, name: &str, kind: TextKind) -> String {
    let mut doc = shot.doc.clone();
    if doc.notes.title.trim().is_empty() {
        doc.notes.title = name.into();
    }
    let plan = &shot.scene.plan;
    let words = script::words(&doc, &shot.material, plan);
    let marks = script::chapters(&doc, plan);
    match kind {
        TextKind::Text => script::transcript(&doc, &words, false),
        TextKind::Markdown => script::transcript(&doc, &words, true),
        TextKind::Srt => script::srt(&words),
        TextKind::Vtt => script::vtt(&doc, &words),
        TextKind::Notes => script::show_notes(&doc, &marks, shot.scene.len() / MS, &words),
        TextKind::Chapters => script::chapters_text(&marks),
        TextKind::ChaptersJson => script::chapters_json(&marks),
    }
}

pub struct ClipJob<'a> {
    app: &'a App,
    shot: &'a Shot,
    o: &'a ClipOptions,
    words: Vec<script::Said>,
    cues: Vec<script::Cue>,
    levels: Vec<f32>,
    names: Vec<String>,
    sound: Vec<[f32; 2]>,
}

pub const FPS: u32 = 30;
/// Social networks cut longer clips off.
const LONGEST_CLIP: i64 = 180_000;

impl<'a> ClipJob<'a> {
    pub fn new(app: &'a App, shot: &'a Shot, o: &'a ClipOptions, ticket: Option<&Ticket>) -> Result<Self> {
        let len = shot.scene.len() / MS;
        if o.from_ms < 0 || o.to_ms <= o.from_ms || o.from_ms >= len {
            return Err(AppError::new("clip", "Choose which words the clip should hold.", "Select them on the tape, then open Audiogram again."));
        }
        if o.to_ms - o.from_ms > LONGEST_CLIP {
            return Err(AppError::new("clip", "A clip can be up to 3 minutes long.", "Select fewer words."));
        }
        let words: Vec<script::Said> = script::words(&shot.doc, &shot.material, &shot.scene.plan).into_iter().filter(|w| w.e > o.from_ms && w.s < o.to_ms).collect();
        let cues = if o.captions { script::cues(&words, picture::caption_width(o.size), 3) } else { vec![] };
        let raw = shot.loud;
        let mut limiter = Limiter::new(shot.doc.master.ceiling);
        let gain = db_to_gain(master_gain(&shot.doc, raw.as_ref()));
        let mut sound = Vec::new();
        let (from, to) = (o.from_ms * MS, o.to_ms.min(len) * MS);
        through(app, &shot.scene, from, to + DELAY as i64, ticket, (0.0, 0.1), |x| {
            limiter.run(x, gain);
            sound.extend_from_slice(x);
            Ok(())
        })?;
        sound.drain(..DELAY.min(sound.len()));
        let n = sound.len();
        for (i, f) in sound.iter_mut().enumerate() {
            let g = (i.min(n - i) as f32 / 960.0).min(1.0);
            *f = [f[0] * g, f[1] * g];
        }
        let mut levels: Vec<f32> = sound.chunks(480).map(|c| (c.iter().map(|f| f[0] * f[0] + f[1] * f[1]).sum::<f32>() / c.len() as f32 / 2.0).sqrt()).collect();
        let top = levels.iter().copied().fold(0.01f32, f32::max);
        levels.iter_mut().for_each(|l| *l = (*l / top).powf(0.7));
        let names = if shot.doc.voices.len() > 1 { shot.doc.voices.iter().map(|v| v.name.clone()).collect() } else { vec![] };
        Ok(Self { app, shot, o, words, cues, levels, names, sound })
    }

    pub fn frame(&self, at: i64) -> Result<tiny_skia::Pixmap> {
        let (w, h) = self.o.size.pixels();
        let mut map = tiny_skia::Pixmap::new(w, h).ok_or_else(|| AppError::invalid("That picture size does not work."))?;
        self.paint(at, &mut map);
        Ok(map)
    }

    fn paint(&self, at: i64, map: &mut tiny_skia::Pixmap) {
        let fonts = self.app.fonts.get_or_init(|| Fonts::load(crate::platform::fonts_dir().as_deref()));
        let title = if self.o.title.trim().is_empty() { self.shot.doc.notes.title.as_str() } else { self.o.title.trim() };
        let clip = picture::Clip { size: self.o.size, look: self.o.look, title, show: self.o.show.trim(), levels: &self.levels, words: &self.words, cues: &self.cues, names: &self.names, from: self.o.from_ms, to: self.o.to_ms };
        picture::draw(&clip, fonts, at, map);
    }

    #[cfg(windows)]
    pub fn export(&self, path: &Path, ticket: &Ticket) -> Result<()> {
        let (w, h) = self.o.size.pixels();
        safely(path, |tmp| {
            let mut m = crate::platform::windows_encode::Movie::new(tmp, w, h, FPS)?;
            let frames = (self.sound.len() as u64 * u64::from(FPS)).div_ceil(48_000);
            let mut map = self.frame(0)?;
            let per = 48_000 / FPS as usize;
            for k in 0..frames {
                if ticket.cancelled() {
                    return Err(AppError::cancelled());
                }
                self.paint((k * 1000 / u64::from(FPS)) as i64, &mut map);
                m.picture(map.data())?;
                let a = (k as usize * per).min(self.sound.len());
                m.sound(&self.sound[a..(a + per).min(self.sound.len())])?;
                ticket.progress(0.1 + 0.9 * (k + 1) as f32 / frames as f32);
            }
            m.finish()
        })
    }
}

impl App {
    pub fn shot(&self, project: &str) -> Result<(Shot, String)> {
        let name = self.db.name(project)?;
        self.with_open(project, |o| Ok((Shot::of(o), name)))
    }

    /// Measures the programme in the background and sets the playback gain.
    pub fn measure_later(self: &Arc<Self>, project: &str) -> Result<()> {
        let (shot, _) = self.shot(project)?;
        // An edit makes an unfinished measurement pointless.
        for (j, c) in super::lock(&self.jobs).iter() {
            if j.kind == JobKind::Measure {
                c.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        }
        if shot.scene.is_empty() {
            return Ok(());
        }
        let ticket = self.ticket(project, JobKind::Measure, "Loudness");
        let id = project.to_owned();
        self.spawn("measure", move |app| {
            let raw = match shot.loud {
                Some(l) => l,
                None => measure(app, &shot.scene, Some(&ticket), (0.0, 0.34))?,
            };
            let shot = Shot { loud: Some(raw), ..shot };
            let (gain, loudness) = if raw.integrated.is_some() { settle(app, &shot, Some(&ticket), (0.0, 1.0))? } else { (0.0, raw) };
            drop(ticket);
            let _ = app.with_open(&id, |o| {
                if o.print == shot.print {
                    o.loud = Some((raw, shot.print));
                    app.player.gain(gain, o.doc.master.ceiling);
                    app.events.send(AppEvent::Loudness { project: id.clone(), loudness, gain });
                }
                Ok(())
            });
            Ok(())
        });
        Ok(())
    }

    pub fn export_audio(self: &Arc<Self>, project: &str, path: PathBuf, o: AudioOptions) -> Result<()> {
        let (shot, name) = self.shot(project)?;
        let label = path.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
        let ticket = self.ticket(project, JobKind::Export, label);
        self.spawn("export", move |app| {
            let l = audio(app, &shot, &name, &path, &o, Some(&ticket))?;
            drop(ticket);
            app.exported(&path, Some(l), missed(&shot, &l));
            Ok(())
        });
        Ok(())
    }

    pub fn export_folder(self: &Arc<Self>, project: &str, dir: PathBuf, o: AudioOptions, texts: Vec<TextKind>) -> Result<()> {
        let (shot, name) = self.shot(project)?;
        let base = super::file_name(&name);
        let ticket = self.ticket(project, JobKind::Export, base.clone());
        self.spawn("export", move |app| {
            std::fs::create_dir_all(&dir)?;
            let work = || -> Result<Loudness> {
                for k in &texts {
                    let (suffix, _, ext) = k.file();
                    std::fs::write(dir.join(format!("{base}{suffix}.{ext}")), text(&shot, &name, *k))?;
                }
                audio(app, &shot, &name, &dir.join(format!("{base}.{}", o.format.extension())), &o, Some(&ticket))
            };
            let r = work();
            if r.is_err() {
                // The folder is new, so nothing of the user's is in it.
                let _ = std::fs::remove_dir_all(&dir);
            }
            let l = r?;
            drop(ticket);
            app.exported(&dir, Some(l), missed(&shot, &l));
            Ok(())
        });
        Ok(())
    }

    #[cfg(windows)]
    pub fn export_clip(self: &Arc<Self>, project: &str, path: PathBuf, o: ClipOptions) -> Result<()> {
        let (shot, _) = self.shot(project)?;
        let label = path.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
        let ticket = self.ticket(project, JobKind::Export, label);
        self.spawn("audiogram", move |app| {
            ClipJob::new(app, &shot, &o, Some(&ticket))?.export(&path, &ticket)?;
            drop(ticket);
            app.exported(&path, None, None);
            Ok(())
        });
        Ok(())
    }
}
