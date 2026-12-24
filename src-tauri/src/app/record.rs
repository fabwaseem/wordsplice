// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Recording: one session at a time, written to disk as it happens.
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{App, AppEvent, lock};
use crate::core::audio::recorder::{Event, Recorder, TrackInput};
use crate::core::audio::source::Source as Input;
use crate::core::audio::wav;
use crate::db::{Source, check_id, new_id};
use crate::error::{AppError, Result};
use crate::platform;

const NO_SPACE: u64 = 500_000_000;

/// Enough to finish the job after a crash.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Marker {
    project: String,
    after: Option<u32>,
    /// Source id and voice name.
    tracks: Vec<(String, String)>,
}

pub struct Session {
    marker: Marker,
    recorder: Recorder,
    _awake: platform::Awake,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub project: String,
    pub elapsed_ms: i64,
    pub paused: bool,
    pub tracks: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackChoice {
    pub name: String,
    /// The computer's own sound instead of a microphone.
    pub system: bool,
    pub device: Option<String>,
    pub side: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordOptions {
    pub project: String,
    pub tracks: Vec<TrackChoice>,
    pub after: Option<u32>,
}

/// Debug builds never touch real devices. They play fixtures.
fn input(t: &TrackChoice, k: usize) -> Result<Box<dyn Input>> {
    let clock = platform::clock();
    #[cfg(debug_assertions)]
    {
        let dir = std::env::var_os("WORDSPLICE_FIXTURE_DIR").map(std::path::PathBuf::from).ok_or_else(|| {
            AppError::new("dev_only", "This is a development build, so it will not open your microphone.", "Set WORDSPLICE_FIXTURE_DIR to a folder with track0.wav.")
        })?;
        let _ = t;
        Ok(Box::new(platform::fixture::FixtureSource { path: dir.join(format!("track{k}.wav")), clock, started: None }))
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = k;
        let input = if t.system { platform::Input::System } else { platform::Input::Microphone(t.device.clone(), t.side) };
        Ok(Box::new(platform::WasapiSource { input, clock }))
    }
}

impl App {
    pub fn recording(&self) -> Option<Status> {
        lock(&self.session).as_ref().map(|s| Status {
            project: s.marker.project.clone(),
            elapsed_ms: s.recorder.elapsed_ms(),
            paused: s.recorder.is_paused(),
            tracks: s.marker.tracks.iter().map(|t| t.1.clone()).collect(),
        })
    }

    fn tell_recording(&self) {
        self.events.send(AppEvent::Recording { status: self.recording() });
    }

    pub fn start_recording(self: &Arc<Self>, o: &RecordOptions) -> Result<()> {
        check_id(&o.project)?;
        self.db.name(&o.project)?;
        if o.tracks.is_empty() || o.tracks.len() > 4 {
            return Err(AppError::invalid("Choose between one and four tracks."));
        }
        let mut slot = lock(&self.session);
        if slot.is_some() {
            return Err(AppError::new("recording", "A recording is already running.", "Stop it before you start another."));
        }
        if platform::free_space(&self.root).unwrap_or(u64::MAX) < NO_SPACE {
            return Err(AppError::new("disk_full", "There is not enough disk space to record.", "Free at least 1 GB on the disk that holds your Wordsplice data."));
        }
        self.player.pause();
        std::fs::create_dir_all(self.project_dir(&o.project))?;
        let mut tracks = Vec::new();
        let mut names = Vec::new();
        for (k, t) in o.tracks.iter().enumerate() {
            let id = new_id();
            tracks.push(TrackInput { path: self.audio_path(&o.project, &id), source: Some(input(t, k)?) });
            let name = if t.name.trim().is_empty() { format!("Speaker {}", k + 1) } else { t.name.trim().to_owned() };
            names.push((id, name));
        }
        let marker = Marker { project: o.project.clone(), after: o.after, tracks: names };
        self.db.set_setting("recording", &marker)?;
        let app = self.clone();
        let recorder = Recorder::start(
            tracks,
            platform::clock(),
            Box::new(|_, _| {}),
            Arc::new(move |e| match e {
                Event::Level { track, peak, .. } => app.events.send(AppEvent::Level { track, peak }),
                Event::Track { track, state, message } => app.events.send(AppEvent::Track { track, state, message }),
                Event::Slept => app.events.send(AppEvent::Notice { message: "The computer slept, so that time is missing from the recording.".into() }),
                Event::Failed { error } => {
                    app.events.problem(error);
                    // Save what there is, away from the writer's own thread.
                    let a = app.clone();
                    std::thread::spawn(move || {
                        if let Err(e) = a.stop_recording() {
                            a.events.problem(e);
                        }
                    });
                }
            }),
        )?;
        *slot = Some(Session { marker, recorder, _awake: platform::stay_awake() });
        drop(slot);
        self.tell_recording();
        Ok(())
    }

    pub fn pause_recording(&self, paused: bool) {
        if let Some(s) = lock(&self.session).as_ref() {
            if paused { s.recorder.pause() } else { s.recorder.resume() }
        }
        self.tell_recording();
    }

    pub fn stop_recording(self: &Arc<Self>) -> Result<()> {
        let Some(s) = lock(&self.session).take() else { return Ok(()) };
        let r = s.recorder.stop();
        self.tell_recording();
        self.keep_recording(&s.marker)?;
        r.map(|_| ())
    }

    pub fn discard_recording(&self) -> Result<()> {
        let Some(s) = lock(&self.session).take() else { return Ok(()) };
        let _ = s.recorder.stop();
        self.tell_recording();
        for (id, _) in &s.marker.tracks {
            let _ = std::fs::remove_file(self.audio_path(&s.marker.project, id));
        }
        self.db.set_setting("recording", &None::<Marker>)
    }

    fn keep_recording(self: &Arc<Self>, m: &Marker) -> Result<()> {
        let mut made: Vec<(Source, String)> = Vec::new();
        let date = chrono::Local::now().format("%d %b %H.%M").to_string();
        for (id, name) in &m.tracks {
            let path = self.audio_path(&m.project, id);
            if path.exists() && wav::recover(&path, 1)? > 4800 {
                made.push((self.study(&m.project, id, &format!("{name}, {date}"), "voice")?, name.clone()));
            }
        }
        if made.is_empty() {
            self.db.set_setting("recording", &None::<Marker>)?;
            return Err(AppError::new("no_recording", "The recording holds no sound.", "Check the microphone and try again."));
        }
        self.add_voices(&m.project, made, m.after)?;
        self.db.set_setting("recording", &None::<Marker>)
    }

    /// Called at start: finishes a recording that a crash or power cut ended.
    pub fn recover_recording(self: &Arc<Self>) -> Result<bool> {
        let Some(m) = self.db.setting::<Option<Marker>>("recording")?.flatten() else { return Ok(false) };
        if self.db.name(&m.project).is_err() {
            self.db.set_setting("recording", &None::<Marker>)?;
            return Ok(false);
        }
        self.keep_recording(&m).map(|()| true)
    }
}
