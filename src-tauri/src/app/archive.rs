// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Projects as single files, for backup and for moving to another computer.
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;

use super::export::{Shot, TextKind, text};
use super::{App, AppEvent, JobKind, Ticket, file_name, remove_dir};
use crate::core::audio::{peaks, wav::WavReader};
use crate::core::edit::doc::{Doc, Material, Take, Word};
use crate::core::edit::plan::MS;
use crate::db::{Source, new_id};
use crate::error::{AppError, Result};

pub const EXT: &str = "wordsplice";
const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Contents {
    format: u32,
    name: String,
    doc: Doc,
    takes: Vec<Take>,
    words: Vec<Word>,
    sources: Vec<Source>,
}

fn damaged(e: impl std::fmt::Display) -> AppError {
    tracing::warn!(error = %e, "project file");
    AppError::new("project_file", "This is not a project file Wordsplice can read.", "Choose a file that ends in .wordsplice. If it came from a download, get it again.")
}

impl App {
    /// Builds a project from parts that came from elsewhere. Every id is new,
    /// because ids are unique in the whole library.
    pub fn rebuild(&self, name: &str, doc: &Doc, m: &Material, sources: Vec<Source>, mut audio: impl FnMut(&str, &Path) -> Result<()>) -> Result<String> {
        let new = self.db.create_project(name, false, &Doc::default())?;
        let work = || -> Result<()> {
            std::fs::create_dir_all(self.project_dir(&new))?;
            let mut ids = HashMap::new();
            for mut s in sources {
                let to = new_id();
                let path = self.audio_path(&new, &to);
                audio(&s.id, &path)?;
                let r = WavReader::open(&path).map_err(damaged)?;
                (s.frames, s.channels) = (r.len() as i64, r.channels() as u16);
                std::fs::write(self.peaks_path(&new, &to), peaks::peaks(&path)?)?;
                ids.insert(std::mem::replace(&mut s.id, to.clone()), to);
                self.db.add_source(&new, &s)?;
            }
            let of = |s: &String| ids.get(s).cloned().ok_or_else(|| damaged("a sound is missing"));
            for t in &m.takes {
                let mut t2 = t.clone();
                t2.id = new_id();
                for k in &mut t2.tracks {
                    k.source = of(&k.source)?;
                }
                let words = m.words.get(t.base as usize..(t.base + t.count) as usize).ok_or_else(|| damaged("words are missing"))?;
                self.db.add_take(&new, &mut t2, words, &[], |_, _| {})?;
            }
            let mut doc = doc.clone();
            for c in &mut doc.music {
                c.source = of(&c.source)?;
            }
            let m = self.db.material(&new)?;
            let doc = doc.check(&m)?;
            let list: HashMap<_, _> = self.db.sources(&new)?.iter().map(|s| self.info(&new, s)).collect();
            let len = self.scene(Default::default(), &doc, &m, &list).len() / MS;
            self.db.save_doc(&new, &doc, len)
        };
        if let Err(e) = work() {
            let _ = self.db.delete_project(&new);
            let _ = remove_dir(&self.project_dir(&new));
            return Err(e);
        }
        Ok(new)
    }

    pub fn write_archive(&self, id: &str, path: &Path, ticket: &Ticket, span: (f32, f32)) -> Result<()> {
        let m = self.db.material(id)?;
        let sources = self.db.sources(id)?;
        let c = Contents { format: FORMAT, name: self.db.name(id)?, doc: self.db.doc(id)?, takes: m.takes, words: m.words, sources: sources.clone() };
        let tmp = path.with_extension("part");
        let work = || -> Result<()> {
            let mut z = zip::ZipWriter::new(File::create(&tmp)?);
            let o = SimpleFileOptions::default().large_file(true);
            z.start_file("project.json", o).map_err(std::io::Error::other)?;
            z.write_all(&serde_json::to_vec(&c)?)?;
            let total: i64 = sources.iter().map(|s| s.frames * i64::from(s.channels) * 3).sum::<i64>().max(1);
            let mut done = 0i64;
            let mut buf = vec![0; 1 << 20];
            for s in &sources {
                z.start_file(format!("audio/{}.wav", s.id), o).map_err(std::io::Error::other)?;
                let mut f = File::open(self.audio_path(id, &s.id))?;
                loop {
                    if ticket.cancelled() {
                        return Err(AppError::cancelled());
                    }
                    let n = f.read(&mut buf)?;
                    if n == 0 {
                        break;
                    }
                    z.write_all(&buf[..n])?;
                    done += n as i64;
                    ticket.progress(span.0 + (span.1 - span.0) * (done as f32 / total as f32).min(1.0));
                }
            }
            z.finish().map_err(std::io::Error::other)?.sync_all()?;
            Ok(crate::platform::move_into_place(&tmp, path)?)
        };
        let r = work();
        if r.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        r
    }

    pub fn read_archive(&self, path: &Path, ticket: &Ticket) -> Result<String> {
        let mut z = zip::ZipArchive::new(File::open(path)?).map_err(damaged)?;
        let mut json = Vec::new();
        z.by_name("project.json").map_err(damaged)?.take(1 << 30).read_to_end(&mut json)?;
        let c: Contents = serde_json::from_slice(&json).map_err(damaged)?;
        if c.format > FORMAT {
            return Err(AppError::new("newer", "This project was saved by a newer version of Wordsplice.", "Install the latest version to open it."));
        }
        let n = c.sources.len().max(1) as f32;
        let mut k = 0.0;
        let name: String = c.name.chars().take(200).collect();
        // A small file can unpack to any size. No sound may be longer than it says it is.
        let sizes: HashMap<_, _> = c.sources.iter().map(|s| (s.id.clone(), s.frames.max(0) as u64 * u64::from(s.channels.min(2)) * 3 + 4096)).collect();
        self.rebuild(&name, &c.doc, &Material { takes: c.takes, words: c.words }, c.sources, |id, dst| {
            if ticket.cancelled() {
                return Err(AppError::cancelled());
            }
            // Names inside the file are only looked up, never used as paths.
            let from = z.by_name(&format!("audio/{id}.wav")).map_err(damaged)?;
            let most = sizes.get(id).copied().unwrap_or(0);
            if std::io::copy(&mut from.take(most + 1), &mut File::create(dst)?)? > most {
                return Err(damaged("a sound is larger than it says"));
            }
            k += 1.0;
            ticket.progress(k / n);
            Ok(())
        })
    }

    pub fn export_project(self: &Arc<Self>, id: &str, path: std::path::PathBuf) -> Result<()> {
        let ticket = self.ticket(id, JobKind::Export, self.db.name(id)?);
        let id = id.to_owned();
        self.spawn("archive", move |app| {
            app.write_archive(&id, &path, &ticket, (0.0, 1.0))?;
            drop(ticket);
            app.exported(&path, None, None);
            Ok(())
        });
        Ok(())
    }

    pub fn import_project(self: &Arc<Self>, path: std::path::PathBuf) {
        let label = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let ticket = self.ticket("", JobKind::Import, label);
        self.spawn("archive", move |app| {
            let id = app.read_archive(&path, &ticket)?;
            drop(ticket);
            app.events.send(AppEvent::Projects);
            app.events.send(AppEvent::Notice { message: format!("\u{201c}{}\u{201d} is in your projects.", app.db.name(&id)?) });
            Ok(())
        });
    }

    /// Everything the user made, in formats other programs can open as well.
    pub fn export_all(self: &Arc<Self>, dir: std::path::PathBuf) -> Result<()> {
        let all: Vec<_> = self.db.projects()?.into_iter().filter(|p| p.trashed.is_none()).collect();
        let ticket = self.ticket("", JobKind::Export, "All projects");
        self.spawn("export-all", move |app| {
            let stamp = chrono::Local::now().format("%Y-%m-%d %H.%M");
            let dir = dir.join(format!("Wordsplice data {stamp}"));
            std::fs::create_dir_all(&dir)?;
            let n = all.len().max(1) as f32;
            for (k, p) in all.iter().enumerate() {
                let stem = format!("{} {}", file_name(&p.name), &p.id[..4]);
                app.write_archive(&p.id, &dir.join(format!("{stem}.{EXT}")), &ticket, (k as f32 / n, (k + 1) as f32 / n))?;
                let shot = app.still(&p.id)?;
                std::fs::write(dir.join(format!("{stem}.md")), text(&shot, &p.name, TextKind::Markdown))?;
            }
            let mut s = app.settings()?;
            s.mic = None;
            std::fs::write(dir.join("settings.json"), serde_json::to_vec_pretty(&s)?)?;
            drop(ticket);
            app.exported(&dir, None, None);
            Ok(())
        });
        Ok(())
    }

    /// A project as saved, without opening it.
    pub fn still(&self, id: &str) -> Result<Shot> {
        let m = self.db.material(id)?;
        let doc = self.db.doc(id)?.check(&m)?;
        let list: HashMap<_, _> = self.db.sources(id)?.iter().map(|s| self.info(id, s)).collect();
        let scene = Arc::new(self.scene(Default::default(), &doc, &m, &list));
        Ok(Shot { print: super::project::fingerprint(&doc), doc, material: Arc::new(m), scene, loud: None })
    }
}
