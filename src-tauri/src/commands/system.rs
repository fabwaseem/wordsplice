// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Settings and the window.
use serde::{Deserialize, Serialize};
use tauri_plugin_opener::OpenerExt;

use super::State;
use crate::app::settings::Settings;
use crate::app::{config, lock};
use crate::error::{AppError, Result};

const WEBSITE: &str = "https://fabwaseem.com/";
const SOURCE: &str = "https://github.com/fabwaseem/wordsplice";

#[tauri::command(async)]
pub fn get_settings(app: State) -> Result<Settings> {
    app.settings()
}

#[tauri::command(async)]
pub fn save_settings(app: State, settings: Settings) -> Result<()> {
    let ok = matches!(settings.theme.as_str(), "system" | "light" | "dark") && (13..=26).contains(&settings.text_size) && settings.language.len() <= 4 && settings.names.len() < 4000;
    if !ok {
        return Err(AppError::invalid("That setting is not valid."));
    }
    app.db.set_setting("app", &settings)?;
    // Another language can make an installed model fit.
    app.transcribe_waiting()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    version: String,
    data_dir: String,
    data_bytes: u64,
    free_bytes: Option<u64>,
    transcription: bool,
    development: bool,
}

#[tauri::command(async)]
pub fn get_info(app: State, handle: tauri::AppHandle) -> Info {
    Info {
        version: handle.package_info().version.to_string(),
        data_dir: app.root.to_string_lossy().into_owned(),
        data_bytes: config::size(&app.root),
        free_bytes: crate::platform::free_space(&app.root),
        transcription: crate::core::speech::engine::cpu_supported(),
        development: cfg!(debug_assertions),
    }
}

#[tauri::command(async)]
pub fn restart(handle: tauri::AppHandle) {
    handle.restart();
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    MicPrivacy,
    DataFolder,
    Website,
    Source,
    Releases,
}

fn opened(r: std::result::Result<(), tauri_plugin_opener::Error>) -> Result<()> {
    r.map_err(|e| {
        tracing::warn!(error = %e, "open");
        AppError::new("open", "Windows could not open that.", "Try again, or open it yourself.")
    })
}

/// Only opens places from this fixed list.
#[tauri::command(async)]
pub fn open_place(app: State, handle: tauri::AppHandle, place: Place) -> Result<()> {
    let o = handle.opener();
    opened(match place {
        Place::Source => o.open_url(SOURCE, None::<&str>),
        Place::Releases => o.open_url(format!("{SOURCE}/releases"), None::<&str>),
        Place::Website => o.open_url(WEBSITE, None::<&str>),
        Place::MicPrivacy => o.open_url("ms-settings:privacy-microphone", None::<&str>),
        Place::DataFolder => o.open_path(app.root.to_string_lossy(), None::<&str>),
    })
}

/// Shows an exported file in its folder. Only files made in this session.
#[tauri::command(async)]
pub fn show_file(app: State, handle: tauri::AppHandle, path: &str) -> Result<()> {
    let p = lock(&app.made).iter().find(|p| p.to_string_lossy() == path).cloned().ok_or_else(|| AppError::not_found("file"))?;
    opened(handle.opener().reveal_item_in_dir(p))
}

/// Closes for good, after the window asked about work that is still running.
#[tauri::command(async)]
pub fn finish_and_close(app: State, handle: tauri::AppHandle) -> Result<()> {
    app.stop_recording()?;
    handle.exit(0);
    Ok(())
}

#[derive(Deserialize)]
pub struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// Tells Windows where our maximise button is, so snap layouts work on it.
#[tauri::command]
pub fn place_max_button(window: tauri::WebviewWindow, rect: Rect) {
    #[cfg(windows)]
    {
        let Ok(hwnd) = window.hwnd() else { return };
        let s = window.scale_factor().unwrap_or(1.0);
        let px = |v: f64| (v * s).round() as i32;
        let w = window.clone();
        crate::platform::windows_window::place_max_button(hwnd.0 as isize, px(rect.x), px(rect.y), px(rect.width), px(rect.height), move |on| {
            use tauri::Emitter;
            let _ = w.emit("max-hover", on);
        });
    }
}

