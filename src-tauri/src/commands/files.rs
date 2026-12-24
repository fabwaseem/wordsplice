// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Everything that goes through a file dialog. Paths never come from the window.
use std::path::PathBuf;

use tauri::WebviewWindow;
use tauri::ipc::Response;
use tauri_plugin_dialog::DialogExt;

use super::State;
use crate::app::archive::EXT;
use crate::app::export::{AudioOptions, ClipJob, ClipOptions, TextKind, text};
use crate::app::ingest::{ImportPlan, Picked};
use crate::app::{file_name, lock};
use crate::core::audio::import::EXTENSIONS;
use crate::core::models;
use crate::error::{AppError, Result};

/// Debug builds can answer dialogs from a folder, so tests need no mouse.
fn scripted() -> Option<PathBuf> {
    if cfg!(any(debug_assertions, feature = "scripted")) { std::env::var_os("WORDSPLICE_DIALOG_DIR").map(PathBuf::from) } else { None }
}

fn pick(w: &WebviewWindow, title: &str, kind: &str, ext: &[&str]) -> Vec<PathBuf> {
    if let Some(d) = scripted() {
        return std::fs::read_to_string(d.join("open.txt")).unwrap_or_default().lines().map(|s| PathBuf::from(s.trim())).filter(|p| p.is_file()).collect();
    }
    let all = w.dialog().file().set_parent(w).set_title(title).add_filter(kind, ext).blocking_pick_files();
    all.unwrap_or_default().into_iter().filter_map(|p| p.into_path().ok()).collect()
}

fn save_as(w: &WebviewWindow, name: &str, kind: &str, ext: &str) -> Option<PathBuf> {
    let name = format!("{}.{ext}", file_name(name));
    if let Some(d) = scripted() {
        return Some(d.join(name));
    }
    let p = w.dialog().file().set_parent(w).set_file_name(name).add_filter(kind, &[ext]).blocking_save_file()?.into_path().ok()?;
    Some(if p.extension().is_some() { p } else { p.with_extension(ext) })
}

fn folder(w: &WebviewWindow, title: &str) -> Option<PathBuf> {
    if let Some(d) = scripted() {
        return Some(d);
    }
    w.dialog().file().set_parent(w).set_title(title).blocking_pick_folder()?.into_path().ok()
}

#[tauri::command(async)]
pub fn pick_media(app: State, window: WebviewWindow) -> Vec<Picked> {
    app.pick(pick(&window, "Import sound", "Audio and video", EXTENSIONS))
}

#[tauri::command(async)]
pub fn import_media(app: State, project: &str, plan: ImportPlan) -> Result<()> {
    app.import(project, plan)
}

/// Each export returns false when the dialog was closed without choosing.
#[tauri::command(async)]
pub fn export_audio(app: State, window: WebviewWindow, project: &str, options: AudioOptions) -> Result<bool> {
    let (shot, name) = app.shot(project)?;
    if shot.scene.plan.pieces.is_empty() && shot.scene.clips.is_empty() {
        return Err(crate::app::export::no_sound());
    }
    let ext = options.format.extension();
    let Some(path) = save_as(&window, &name, &ext.to_uppercase(), ext) else { return Ok(false) };
    app.export_audio(project, path, options).map(|()| true)
}

#[tauri::command(async)]
pub fn export_text(app: State, window: WebviewWindow, project: &str, kind: TextKind) -> Result<bool> {
    let (shot, name) = app.shot(project)?;
    let (suffix, label, ext) = kind.file();
    let body = text(&shot, &name, kind);
    let Some(path) = save_as(&window, &format!("{name}{suffix}"), label, ext) else { return Ok(false) };
    std::fs::write(&path, body)?;
    app.exported(&path, None, None);
    Ok(true)
}

/// Everything an episode needs to go out, in one new folder.
#[tauri::command(async)]
pub fn export_folder(app: State, window: WebviewWindow, project: &str, options: AudioOptions, texts: Vec<TextKind>) -> Result<bool> {
    let (shot, name) = app.shot(project)?;
    if shot.scene.plan.pieces.is_empty() && shot.scene.clips.is_empty() {
        return Err(crate::app::export::no_sound());
    }
    let Some(dir) = folder(&window, "Where should the episode folder go?") else { return Ok(false) };
    let base = file_name(&name);
    // Never writes into a folder that is already there.
    let dir = (1..1000).map(|n| dir.join(if n == 1 { base.clone() } else { format!("{base} {n}") })).find(|d| !d.exists()).ok_or_else(|| AppError::invalid("Choose another folder."))?;
    app.export_folder(project, dir, options, texts.into_iter().take(8).collect()).map(|()| true)
}

/// The same texts, for the clipboard and for a preview.
#[tauri::command(async)]
pub fn get_text(app: State, project: &str, kind: TextKind) -> Result<String> {
    let (shot, name) = app.shot(project)?;
    Ok(text(&shot, &name, kind))
}

#[tauri::command(async)]
pub fn export_clip(app: State, window: WebviewWindow, project: &str, options: ClipOptions) -> Result<bool> {
    let (_, name) = app.shot(project)?;
    let title = if options.title.trim().is_empty() { name } else { options.title.trim().to_owned() };
    let Some(path) = save_as(&window, &format!("{title} clip"), "Video", "mp4") else { return Ok(false) };
    app.export_clip(project, path, options).map(|()| true)
}

/// One frame of the audiogram as a PNG.
#[tauri::command(async)]
pub fn preview_clip(app: State, project: &str, options: ClipOptions, at_ms: i64) -> Result<Response> {
    let (shot, _) = app.shot(project)?;
    let map = ClipJob::new(&app, &shot, &options, None)?.frame(at_ms.clamp(0, 600_000))?;
    let png = map.encode_png().map_err(|_| AppError::invalid("The preview could not be drawn."))?;
    Ok(Response::new(png))
}

#[tauri::command(async)]
pub fn export_project(app: State, window: WebviewWindow, project: &str) -> Result<bool> {
    let Some(path) = save_as(&window, &app.db.name(project)?, "Wordsplice project", EXT) else { return Ok(false) };
    app.export_project(project, path).map(|()| true)
}

#[tauri::command(async)]
pub fn import_project(app: State, window: WebviewWindow) -> bool {
    let files = pick(&window, "Open project file", "Wordsplice project", &[EXT]);
    let any = !files.is_empty();
    files.into_iter().for_each(|f| app.import_project(f));
    any
}

#[tauri::command(async)]
pub fn export_all(app: State, window: WebviewWindow) -> Result<bool> {
    let Some(dir) = folder(&window, "Where should your data go?") else { return Ok(false) };
    app.export_all(dir).map(|()| true)
}

/// Copies the library and says where it went. The app must restart to use it.
#[tauri::command(async)]
pub fn move_library(app: State, window: WebviewWindow) -> Result<Option<String>> {
    use tauri::Manager;
    if app.recording().is_some() || !lock(&app.jobs).is_empty() {
        return Err(AppError::new("busy", "Wordsplice is still working.", "Wait until recordings, imports and exports have finished."));
    }
    let Some(dir) = folder(&window, "Where should your library live?") else { return Ok(None) };
    let config = window.path().app_config_dir().map_err(std::io::Error::other)?;
    app.move_to(&config, &dir).map(|p| Some(p.to_string_lossy().into_owned()))
}

#[tauri::command(async)]
pub fn add_model_file(app: State, window: WebviewWindow) -> Result<Option<String>> {
    let Some(p) = pick(&window, "Choose a speech model", "Whisper model", &["bin"]).into_iter().next() else { return Ok(None) };
    let m = models::import_file(&p, &app.models_dir())?;
    app.transcribe_waiting()?;
    Ok(Some(m.id.into()))
}
