// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

pub mod app;
mod commands;
pub mod core;
pub mod db;
pub mod error;
pub mod platform;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{DragDropEvent, Manager, WindowEvent};

use app::{App, AppEvent, JobKind};

fn start_logging(dir: &std::path::Path) -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::EnvFilter;
    let file = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("wordsplice")
        .filename_suffix("log")
        .max_log_files(7)
        .build(dir)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(file);
    let filter = EnvFilter::try_from_env("WORDSPLICE_LOG").unwrap_or_else(|_| EnvFilter::new("warn,wordsplice_lib=info"));
    tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false).with_writer(writer).try_init().ok()?;
    Some(guard)
}

/// Shows a plain message when the window cannot even open.
fn fatal(message: &str) -> ! {
    tracing::error!(message, "fatal");
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        use windows::core::{HSTRING, w};
        // SAFETY: both strings live for the call.
        unsafe { MessageBoxW(None, &HSTRING::from(message), w!("Wordsplice"), MB_OK | MB_ICONERROR) };
    }
    #[cfg(not(windows))]
    eprintln!("{message}");
    std::process::exit(1)
}

/// After a crash the web view of the old process can hold its folder for a
/// moment longer, so a refusal is tried again before it is reported.
fn open_window(app: &tauri::AppHandle) {
    let Some(config) = app.config().app.windows.first() else { return };
    let mut tries = 0;
    while let Err(e) = tauri::WebviewWindowBuilder::from_config(app, config).and_then(|w| w.build()) {
        tracing::warn!(error = %e, tries, "window");
        tries += 1;
        if tries > 60 {
            fatal(&format!("Wordsplice could not open its window.\n\n{e}\n\nYour projects are safe. Wait a minute and start Wordsplice again. If that does not help, restart Windows."));
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
}

/// Project files from a double click or a second start.
fn open_files(app: &Arc<App>, args: impl Iterator<Item = String>) {
    for p in args.skip(1).map(PathBuf::from).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(app::archive::EXT)) && p.is_file()) {
        app.import_project(p);
    }
}

pub fn run() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|t, args, _| {
            if let Some(w) = t.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
            if let Some(app) = t.try_state::<Arc<App>>() {
                open_files(app.inner(), args.into_iter());
            }
        }))
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|t| {
            let handle = t.handle().clone();
            let config = t.path().app_config_dir()?;
            let root = app::config::data_root(&config, &t.path().app_local_data_dir()?);
            if let Err(e) = std::fs::create_dir_all(root.join("logs")) {
                fatal(&format!("Wordsplice cannot use its data folder:\n{}\n\n{e}\n\nReconnect the drive, or delete location.json in {} to start in the default folder.", root.display(), config.display()));
            }
            if let Some(guard) = start_logging(&root.join("logs")) {
                t.manage(guard);
            }
            let app = match App::open(root) {
                Ok(a) => Arc::new(a),
                Err(e) => fatal(&format!("{}\n\n{}", e.message, e.hint)),
            };
            t.manage(app.clone());
            open_window(&handle);
            // Away from the window, so it opens at once.
            app.spawn("start", |app| {
                if app.recover_recording()? {
                    app.events.send(AppEvent::Projects);
                    app.events.send(AppEvent::Notice { message: "The recording that was cut off has been saved in its project.".into() });
                }
                open_files(app, std::env::args());
                app.transcribe_waiting()
            });
            Ok(())
        })
        .on_window_event(|w, e| {
            let Some(app) = w.try_state::<Arc<App>>() else { return };
            match e {
                WindowEvent::CloseRequested { api, .. } => {
                    let reason = if app.recording().is_some() {
                        "recording"
                    } else if app.busy(None, &[JobKind::Export]) {
                        "export"
                    } else if app.busy(None, &[JobKind::Import]) {
                        "import"
                    } else {
                        return;
                    };
                    api.prevent_close();
                    app.events.send(AppEvent::ConfirmClose { reason: reason.into() });
                }
                WindowEvent::DragDrop(d) => match d {
                    DragDropEvent::Enter { .. } => app.events.send(AppEvent::DragOver { over: true }),
                    DragDropEvent::Leave => app.events.send(AppEvent::DragOver { over: false }),
                    DragDropEvent::Drop { paths, .. } => {
                        app.events.send(AppEvent::DragOver { over: false });
                        let (projects, media): (Vec<_>, Vec<_>) = paths.iter().cloned().partition(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(app::archive::EXT)));
                        projects.into_iter().for_each(|p| app.import_project(p));
                        if !media.is_empty() {
                            app.spawn("drop", move |app| {
                                app.events.send(AppEvent::Dropped { files: app.pick(media) });
                                Ok(())
                            });
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::library::connect,
            commands::library::list_projects,
            commands::library::create_project,
            commands::library::add_sample,
            commands::library::open_project,
            commands::library::close_project,
            commands::library::rename_project,
            commands::library::trash_project,
            commands::library::delete_project,
            commands::library::duplicate_project,
            commands::library::next_episode,
            commands::files::export_folder,
            commands::library::save_doc,
            commands::library::get_timing,
            commands::library::save_view,
            commands::library::get_peaks,
            commands::library::find_tidy,
            commands::library::list_versions,
            commands::library::save_version,
            commands::library::restore_version,
            commands::library::delete_version,
            commands::library::cancel_job,
            commands::library::transcribe,
            commands::library::shift_track,
            commands::sound::play,
            commands::sound::pause,
            commands::sound::seek,
            commands::sound::set_speed,
            commands::sound::measure,
            commands::sound::eq_curve,
            commands::sound::list_microphones,
            commands::sound::start_recording,
            commands::sound::set_paused,
            commands::sound::stop_recording,
            commands::sound::discard_recording,
            commands::sound::list_models,
            commands::sound::download_model,
            commands::sound::cancel_download,
            commands::sound::delete_model,
            commands::files::pick_media,
            commands::files::import_media,
            commands::files::export_audio,
            commands::files::export_text,
            commands::files::get_text,
            commands::files::export_clip,
            commands::files::preview_clip,
            commands::files::export_project,
            commands::files::import_project,
            commands::files::export_all,
            commands::files::move_library,
            commands::files::add_model_file,
            commands::system::get_settings,
            commands::system::save_settings,
            commands::system::get_info,
            commands::system::restart,
            commands::system::open_place,
            commands::system::show_file,
            commands::system::finish_and_close,
            commands::system::place_max_button,
        ])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        fatal(&format!("Wordsplice could not start.\n\n{e}"));
    }
}
