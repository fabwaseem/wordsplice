// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Playing, recording and speech models.
use serde::Serialize;

use super::State;
use crate::app::{lock, record::RecordOptions};
use crate::core::dsp::chain::{Clean, curve};
use crate::core::models::{self, MODELS, Model};
use crate::error::{AppError, Result};
use crate::platform::InputDevice;

#[tauri::command(async)]
pub fn play(app: State, from_ms: i64, to_ms: Option<i64>) {
    app.player.play(from_ms.max(0), to_ms);
}

#[tauri::command(async)]
pub fn pause(app: State) {
    app.player.pause();
}

#[tauri::command(async)]
pub fn seek(app: State, ms: i64) {
    app.player.seek(ms.max(0));
}

#[tauri::command(async)]
pub fn set_speed(app: State, speed: f64) {
    app.player.speed(if speed.is_finite() { speed.clamp(0.5, 3.0) } else { 1.0 });
}

#[tauri::command(async)]
pub fn measure(app: State, project: &str) -> Result<()> {
    app.measure_later(project)
}

#[tauri::command(async)]
pub fn eq_curve(clean: Clean, hz: Vec<f64>) -> Vec<f32> {
    curve(&clean.tidy(), &hz[..hz.len().min(400)])
}

#[tauri::command(async)]
pub fn list_microphones() -> Result<Vec<InputDevice>> {
    // Development builds never touch real devices.
    #[cfg(debug_assertions)]
    return Ok(vec![InputDevice { id: "test".into(), name: "Test sound (development build)".into(), default: true }]);
    #[cfg(not(debug_assertions))]
    crate::platform::microphones()
}

#[tauri::command(async)]
pub fn start_recording(app: State, options: RecordOptions) -> Result<()> {
    app.start_recording(&options)
}

#[tauri::command(async)]
pub fn set_paused(app: State, paused: bool) {
    app.pause_recording(paused);
}

#[tauri::command(async)]
pub fn stop_recording(app: State) -> Result<()> {
    app.stop_recording()
}

#[tauri::command(async)]
pub fn discard_recording(app: State) -> Result<()> {
    app.discard_recording()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRow {
    #[serde(flatten)]
    model: Model,
    installed: bool,
    /// Bytes of an unfinished download.
    partial: u64,
    /// The one that will be used now.
    active: bool,
}

#[tauri::command(async)]
pub fn list_models(app: State) -> Result<Vec<ModelRow>> {
    let dir = app.models_dir();
    let active = app.model_for(&app.settings()?).map(|m| m.id);
    Ok(MODELS.iter().map(|m| ModelRow { model: *m, installed: models::installed(&dir, m), partial: models::partial(&dir, m), active: active == Some(m.id) }).collect())
}

#[tauri::command(async)]
pub fn download_model(app: State, id: &str) -> Result<()> {
    let m = models::find(id)?;
    if crate::platform::free_space(&app.root).is_some_and(|f| f < m.bytes + 200_000_000) {
        return Err(AppError::new("disk_full", "There is not enough disk space for this model.", "Free some space, or choose a smaller model."));
    }
    app.download_model(id)
}

#[tauri::command(async)]
pub fn cancel_download(app: State) {
    app.cancel_download();
}

#[tauri::command(async)]
pub fn delete_model(app: State, id: &str) -> Result<()> {
    let _idle = app.engine.try_lock().map_err(|_| AppError::new("busy", "The model is in use.", "Wait for the transcription to finish."))?;
    if lock(&app.download).as_ref().is_some_and(|d| d.0 == id) {
        return Err(AppError::new("busy", "This model is being downloaded.", "Stop the download first."));
    }
    let m = models::find(id)?;
    let _ = std::fs::remove_file(models::path(&app.models_dir(), m).with_extension("bin.part"));
    match std::fs::remove_file(models::path(&app.models_dir(), m)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}
