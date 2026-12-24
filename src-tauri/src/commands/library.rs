// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Projects, their edits and their history.
use serde::Serialize;
use tauri::ipc::{Channel, Response};

use super::State;
use crate::app::project::{ProjectData, timing};
use crate::app::{AppEvent, Job, JobKind, lock, record};
use crate::core::edit::doc::Doc;
use crate::core::tidy::{self, Find};
use crate::db::{ProjectRow, VersionRow, check_id};
use crate::error::{AppError, Result};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    jobs: Vec<Job>,
    recording: Option<record::Status>,
    download: Option<String>,
}

/// The window listens here from now on.
#[tauri::command(async)]
pub fn connect(app: State, events: Channel<AppEvent>) -> Hello {
    app.events.connect(events);
    Hello { jobs: app.job_list(), recording: app.recording(), download: lock(&app.download).as_ref().map(|d| d.0.clone()) }
}

fn name(s: &str) -> Result<String> {
    let s: String = s.trim().chars().take(200).collect();
    if s.is_empty() { Err(AppError::invalid("Give it a name first.")) } else { Ok(s) }
}

#[tauri::command(async)]
pub fn list_projects(app: State) -> Result<Vec<ProjectRow>> {
    app.db.projects()
}

#[tauri::command(async)]
pub fn create_project(app: State, title: &str) -> Result<String> {
    app.db.create_project(&name(title)?, false, &Doc::default())
}

#[tauri::command(async)]
pub fn add_sample(app: State) -> Result<String> {
    app.sample()
}

#[tauri::command(async)]
pub fn open_project(app: State, id: &str) -> Result<ProjectData> {
    app.load(id)
}

#[tauri::command(async)]
pub fn close_project(app: State) {
    app.close_project();
}

#[tauri::command(async)]
pub fn rename_project(app: State, id: &str, title: &str) -> Result<()> {
    check_id(id)?;
    app.db.rename_project(id, &name(title)?)
}

#[tauri::command(async)]
pub fn trash_project(app: State, id: &str, trashed: bool) -> Result<()> {
    check_id(id)?;
    if app.recording().is_some_and(|r| r.project == id) {
        return Err(AppError::new("recording", "This project is recording.", "Stop the recording first."));
    }
    if trashed {
        app.cancel_project(id);
    }
    app.db.trash_project(id, trashed)
}

#[tauri::command(async)]
pub fn delete_project(app: State, id: &str) -> Result<()> {
    app.delete_project(id)
}

#[tauri::command(async)]
pub fn duplicate_project(app: State, id: &str) -> Result<String> {
    app.duplicate_project(id)
}

/// A new episode set up like an earlier one.
#[tauri::command(async)]
pub fn next_episode(app: State, id: &str, title: &str) -> Result<String> {
    app.next_episode(id, &name(title)?)
}

#[tauri::command(async)]
pub fn save_doc(app: State, id: &str, rev: u64, doc: Doc) -> Result<Response> {
    app.save(id, rev, doc).map(Response::new)
}

#[tauri::command(async)]
pub fn get_timing(app: State, id: &str) -> Result<Response> {
    app.with_open(id, |o| Ok(Response::new(timing(&o.scene, o.material.words.len()))))
}

#[tauri::command(async)]
pub fn save_view(app: State, id: &str, view: serde_json::Value) -> Result<()> {
    check_id(id)?;
    if view.to_string().len() > 20_000 {
        return Err(AppError::invalid("That view is too large to keep."));
    }
    app.db.save_view(id, &view)
}

#[tauri::command(async)]
pub fn get_peaks(app: State, project: &str, source: &str) -> Result<Response> {
    check_id(project)?;
    check_id(source)?;
    Ok(Response::new(std::fs::read(app.peaks_path(project, source))?))
}

#[tauri::command(async)]
pub fn find_tidy(app: State, project: &str, options: tidy::Options) -> Result<Vec<Find>> {
    let (doc, m) = app.with_open(project, |o| Ok((o.doc.clone(), o.material.clone())))?;
    let mut s = app.settings()?;
    s.tidy = tidy::Options { language: s.language.clone(), ..options };
    app.db.set_setting("app", &s)?;
    Ok(tidy::find(&doc, &m.trimmed(&doc), &s.tidy))
}

#[tauri::command(async)]
pub fn list_versions(app: State, project: &str) -> Result<Vec<VersionRow>> {
    app.db.versions(project)
}

#[tauri::command(async)]
pub fn save_version(app: State, project: &str, label: &str) -> Result<()> {
    app.db.add_version(project, &name(label)?, false).map(|_| ())
}

/// Goes back to an earlier edit. What was there is kept as a version too.
#[tauri::command(async)]
pub fn restore_version(app: State, project: &str, version: i64) -> Result<()> {
    let doc = app.db.version_doc(project, version)?;
    app.db.add_version(project, "Before going back", true)?;
    app.replace_doc(project, &doc)
}

#[tauri::command(async)]
pub fn delete_version(app: State, project: &str, version: i64) -> Result<()> {
    app.db.delete_version(project, version)
}

#[tauri::command(async)]
pub fn cancel_job(app: State, id: &str) {
    app.cancel_job(id);
}

#[tauri::command(async)]
pub fn transcribe(app: State, project: &str, take: &str) -> Result<()> {
    if app.busy(Some(project), &[JobKind::Import]) {
        return Err(AppError::new("busy", "Wait until the import has finished.", "Then start the transcription."));
    }
    app.transcribe(project, take)
}

#[tauri::command(async)]
pub fn shift_track(app: State, project: &str, take: &str, track: usize, offset_ms: i64) -> Result<()> {
    check_id(project)?;
    app.shift_track(project, take, track, offset_ms.clamp(-600_000, 600_000))
}
