// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Glue between the core and the window: state, background jobs and events.
pub mod archive;
pub mod config;
pub mod export;
pub mod ingest;
pub mod player;
pub mod project;
pub mod record;
pub mod sample;
pub mod settings;
pub mod transcribe;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::Serialize;
use tauri::ipc::Channel;

use crate::core::audio::recorder::TrackState;
use crate::core::dsp::chain::Profile;
use crate::core::dsp::loudness::Loudness;
use crate::core::render::voice::Cache;
use crate::db::Db;
use crate::error::{AppError, Result};

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Everything the window can be told about.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AppEvent {
    Jobs { jobs: Vec<Job> },
    Play { event: player::PlayEvent },
    /// The project changed outside the window's own edits, such as when a
    /// transcript is ready. The window loads it again.
    Reload { project: String, message: Option<String> },
    Projects,
    Loudness { project: String, loudness: Loudness, gain: f32 },
    Download { model: String, done: u64, total: u64, state: DownloadState, error: Option<AppError> },
    Dropped { files: Vec<ingest::Picked> },
    DragOver { over: bool },
    Recording { status: Option<record::Status> },
    Level { track: usize, peak: f32 },
    Track { track: usize, state: TrackState, message: Option<String> },
    Exported { path: String, loudness: Option<Loudness>, note: Option<String> },
    Notice { message: String },
    Problem { error: AppError },
    ConfirmClose { reason: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DownloadState {
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum JobKind {
    Import,
    Transcribe,
    Export,
    Measure,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub project: String,
    pub kind: JobKind,
    pub label: String,
    /// 0 to 1. None while waiting its turn.
    pub progress: Option<f32>,
}

#[derive(Default)]
pub struct Events(Mutex<Option<Channel<AppEvent>>>);

impl Events {
    pub fn connect(&self, c: Channel<AppEvent>) {
        *lock(&self.0) = Some(c);
    }

    pub fn send(&self, e: AppEvent) {
        if let Some(c) = lock(&self.0).as_ref() {
            let _ = c.send(e);
        }
    }

    pub fn problem(&self, error: AppError) {
        if !error.is_cancelled() {
            self.send(AppEvent::Problem { error });
        }
    }
}

/// A running or waiting job. Dropping it takes it off the list.
pub struct Ticket {
    app: Arc<App>,
    id: String,
    pub cancel: Arc<AtomicBool>,
}

impl Ticket {
    pub fn progress(&self, p: f32) {
        let mut jobs = lock(&self.app.jobs);
        let Some((j, _)) = jobs.iter_mut().find(|j| j.0.id == self.id) else { return };
        if j.progress.is_none_or(|old| p - old >= 0.005 || p >= 1.0) {
            j.progress = Some(p);
            drop(jobs);
            self.app.jobs_changed();
        }
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        lock(&self.app.jobs).retain(|j| j.0.id != self.id);
        self.app.jobs_changed();
    }
}

pub struct App {
    pub root: PathBuf,
    pub db: Db,
    pub events: Arc<Events>,
    pub jobs: Mutex<Vec<(Job, Arc<AtomicBool>)>>,
    pub open: Mutex<Option<project::Open>>,
    pub player: player::Player,
    pub cache: Arc<Cache>,
    pub picked: Mutex<HashMap<String, PathBuf>>,
    /// Files made this session, the only ones the window may ask to show.
    pub made: Mutex<Vec<PathBuf>>,
    pub session: Mutex<Option<record::Session>>,
    pub download: Mutex<Option<(String, Arc<AtomicBool>)>>,
    /// Only one transcription at a time; it uses many threads.
    pub engine: Mutex<()>,
    /// Speech loudness of one voice on a shared track.
    pub shared: Mutex<HashMap<u64, Arc<Profile>>>,
    pub fonts: std::sync::OnceLock<crate::core::render::picture::Fonts>,
}

impl App {
    pub fn open(root: PathBuf) -> Result<Self> {
        for d in ["projects", "models"] {
            std::fs::create_dir_all(root.join(d))?;
        }
        let db = Db::open(&root.join("wordsplice.db"))?;
        let events = Arc::new(Events::default());
        let cache = Arc::new(Cache::new(256));
        let tell = events.clone();
        let player = player::Player::new(cache.clone(), Arc::new(move |event| tell.send(AppEvent::Play { event })))?;
        Ok(Self {
            root,
            db,
            events,
            jobs: Mutex::default(),
            open: Mutex::default(),
            player,
            cache,
            picked: Mutex::default(),
            made: Mutex::default(),
            session: Mutex::default(),
            download: Mutex::default(),
            engine: Mutex::default(),
            shared: Mutex::default(),
            fonts: std::sync::OnceLock::new(),
        })
    }

    pub fn project_dir(&self, id: &str) -> PathBuf {
        self.root.join("projects").join(id)
    }

    pub fn audio_path(&self, project: &str, source: &str) -> PathBuf {
        self.project_dir(project).join(format!("{source}.wav"))
    }

    pub fn peaks_path(&self, project: &str, source: &str) -> PathBuf {
        self.project_dir(project).join(format!("{source}.peaks"))
    }

    pub fn models_dir(&self) -> PathBuf {
        self.root.join("models")
    }

    pub fn ticket(self: &Arc<Self>, project: &str, kind: JobKind, label: impl Into<String>) -> Ticket {
        let id = crate::db::new_id();
        let cancel = Arc::new(AtomicBool::new(false));
        lock(&self.jobs).push((Job { id: id.clone(), project: project.into(), kind, label: label.into(), progress: None }, cancel.clone()));
        self.jobs_changed();
        Ticket { app: self.clone(), id, cancel }
    }

    pub fn job_list(&self) -> Vec<Job> {
        lock(&self.jobs).iter().map(|j| j.0.clone()).collect()
    }

    fn jobs_changed(&self) {
        self.events.send(AppEvent::Jobs { jobs: self.job_list() });
    }

    pub fn cancel_job(&self, id: &str) {
        for (j, c) in lock(&self.jobs).iter() {
            if j.id == id {
                c.store(true, Ordering::SeqCst);
            }
        }
    }

    pub fn cancel_project(&self, project: &str) {
        for (j, c) in lock(&self.jobs).iter() {
            if j.project == project {
                c.store(true, Ordering::SeqCst);
            }
        }
    }

    pub fn busy(&self, project: Option<&str>, kinds: &[JobKind]) -> bool {
        lock(&self.jobs).iter().any(|(j, _)| project.is_none_or(|p| p == j.project) && kinds.contains(&j.kind))
    }

    pub fn exported(&self, path: &Path, loudness: Option<Loudness>, note: Option<String>) {
        lock(&self.made).push(path.to_owned());
        self.events.send(AppEvent::Exported { path: path.to_string_lossy().into_owned(), loudness, note });
    }

    /// Runs work on its own thread and reports a failure to the window.
    pub fn spawn(self: &Arc<Self>, name: &str, work: impl FnOnce(&Arc<Self>) -> Result<()> + Send + 'static) {
        let app = self.clone();
        let r = std::thread::Builder::new().name(name.into()).spawn(move || {
            // A fault in one job must end as a message, not as a missing one.
            let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&app)));
            match done {
                Ok(Ok(())) => {}
                Ok(Err(e)) => app.events.problem(e),
                Err(_) => app.events.problem(AppError::new("fault", "Something went wrong in the background.", "Try again. Your project is saved.")),
            }
        });
        if let Err(e) = r {
            self.events.problem(e.into());
        }
    }
}

pub fn remove_dir(p: &Path) -> Result<()> {
    match std::fs::remove_dir_all(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// A name that Windows accepts for a file.
pub fn file_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).take(120).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ").trim_end_matches('.').to_owned();
    let stem = t.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    if t.is_empty() || reserved { format!("Episode {t}").trim().to_owned() } else { t }
}

#[cfg(test)]
mod tests {
    #[test]
    fn file_names_are_safe() {
        assert_eq!(super::file_name("What: is/this? "), "What is this");
        assert_eq!(super::file_name("con"), "Episode con");
        assert_eq!(super::file_name("..."), "Episode");
    }
}
