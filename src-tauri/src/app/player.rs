// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Playback. One thread works out sound a little ahead, another feeds the
//! sound card, so a slow moment in one never clicks in the other.
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::lock;
use crate::core::dsp::limiter::Limiter;
use crate::core::dsp::stretch::Stretch;
use crate::core::dsp::{db_to_gain, gain_to_db};
use crate::core::edit::plan::MS;
use crate::core::render::mixer::{Mixer, Scene};
use crate::core::render::voice::Cache;
use crate::error::AppError;

const CHUNK: usize = 960; // 20 ms
/// How far ahead sound is prepared.
const AHEAD: usize = 48_000 / 4;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "type", rename_all_fields = "camelCase")]
pub enum PlayEvent {
    At { ms: i64, playing: bool, left: f32, right: f32 },
    Failed { error: AppError },
}

type Tell = Arc<dyn Fn(PlayEvent) + Send + Sync>;

enum Order {
    Scene(Arc<Scene>),
    Play { from: i64, to: Option<i64> },
    Pause,
    Seek(i64),
    Speed(f64),
    Gain(f32, f32),
}

struct Block {
    ms: i64,
    frames: Vec<[f32; 2]>,
    /// Position inside `frames`.
    used: usize,
}

#[derive(Default)]
struct Queue {
    blocks: VecDeque<Block>,
    held: usize,
    playing: bool,
    /// The producer has reached the end of what was asked for.
    ended: bool,
    quit: bool,
}

struct Shared {
    q: Mutex<Queue>,
    wake: Condvar,
}

pub struct Player {
    tx: Sender<Order>,
    shared: Arc<Shared>,
}

impl Player {
    pub fn new(cache: Arc<Cache>, tell: Tell) -> std::io::Result<Self> {
        let (tx, rx) = channel();
        let shared = Arc::new(Shared { q: Mutex::default(), wake: Condvar::new() });
        let (s, t) = (shared.clone(), tell.clone());
        std::thread::Builder::new().name("mixer".into()).spawn(move || produce(&rx, &s, &cache, &t))?;
        let s = shared.clone();
        std::thread::Builder::new().name("sound-out".into()).spawn(move || consume(&s, &tell))?;
        Ok(Self { tx, shared })
    }

    fn send(&self, o: Order) {
        let _ = self.tx.send(o);
    }

    pub fn scene(&self, s: Arc<Scene>) {
        self.send(Order::Scene(s));
    }

    pub fn play(&self, from_ms: i64, to_ms: Option<i64>) {
        self.send(Order::Play { from: from_ms * MS, to: to_ms.map(|t| t * MS) });
    }

    pub fn pause(&self) {
        // At once, without waiting for the mixer.
        lock(&self.shared.q).playing = false;
        self.send(Order::Pause);
    }

    pub fn seek(&self, ms: i64) {
        self.send(Order::Seek(ms * MS));
    }

    pub fn speed(&self, s: f64) {
        self.send(Order::Speed(s.clamp(0.5, 3.0)));
    }

    /// The gain that brings the programme to its target, and the ceiling, dB.
    pub fn gain(&self, db: f32, ceiling: f32) {
        self.send(Order::Gain(db, ceiling));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        lock(&self.shared.q).quit = true;
        self.shared.wake.notify_all();
    }
}

fn produce(rx: &Receiver<Order>, shared: &Shared, cache: &Arc<Cache>, tell: &Tell) {
    let mut mixer: Option<Mixer> = None;
    let (mut at, mut to) = (0i64, None::<i64>);
    let (mut speed, mut gain, mut ceiling) = (1.0, 0f32, -1f32);
    let mut limiter = Limiter::new(ceiling);
    let mut stretch = Stretch::new(speed);
    let mut playing = false;
    let mut buf = vec![[0f32; 2]; CHUNK];
    loop {
        let full = lock(&shared.q).held >= AHEAD;
        let order = if playing && !full {
            match rx.try_recv() {
                Ok(o) => Some(o),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(_) => return,
            }
        } else {
            match rx.recv_timeout(Duration::from_millis(if playing { 10 } else { 500 })) {
                Ok(o) => Some(o),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        };
        if let Some(o) = order {
            let mut fresh = true;
            match o {
                Order::Scene(s) => {
                    mixer = Some(Mixer::new(s, cache.clone()));
                    // What is already queued plays on; the window seeks if the
                    // words around the playhead have moved.
                    fresh = false;
                }
                Order::Play { from, to: end } => {
                    (at, to) = (from.max(0), end);
                    playing = mixer.is_some();
                }
                Order::Pause => playing = false,
                Order::Seek(p) => {
                    at = p.max(0);
                    to = None;
                }
                Order::Speed(s) => {
                    speed = s;
                    at = lock(&shared.q).blocks.front().map_or(at, |b| b.ms * MS);
                }
                Order::Gain(g, c) => {
                    (gain, fresh) = (g, false);
                    if (c - ceiling).abs() > 0.01 {
                        ceiling = c;
                        limiter = Limiter::new(ceiling);
                    }
                }
            }
            if fresh {
                stretch = Stretch::new(speed);
                limiter = Limiter::new(ceiling);
                let mut q = lock(&shared.q);
                q.blocks.clear();
                (q.held, q.ended, q.playing) = (0, false, playing);
                drop(q);
                shared.wake.notify_all();
                tell(PlayEvent::At { ms: at / MS, playing, left: 0.0, right: 0.0 });
            }
            continue;
        }
        let Some(m) = &mut mixer else { continue };
        let end = to.unwrap_or(i64::MAX).min(m.len());
        if at >= end {
            playing = false;
            lock(&shared.q).ended = true;
            shared.wake.notify_all();
            continue;
        }
        buf.fill([0.0; 2]);
        if let Err(e) = m.render(at, &mut buf) {
            tracing::error!(error = %e, "render");
            playing = false;
            lock(&shared.q).playing = false;
            tell(PlayEvent::Failed { error: AppError::new("missing_audio", "A recording in this project could not be read.", "Check that the disk with your Wordsplice data is connected, then reopen the project.") });
            continue;
        }
        let n = ((end - at) as usize).min(CHUNK);
        limiter.run(&mut buf[..n], db_to_gain(gain));
        let mut out = Vec::with_capacity(CHUNK * 2);
        stretch.push(&buf[..n], &mut out);
        let ms = at / MS;
        at += n as i64;
        if !out.is_empty() {
            let mut q = lock(&shared.q);
            q.held += out.len();
            q.blocks.push_back(Block { ms, frames: out, used: 0 });
            drop(q);
            shared.wake.notify_all();
        }
    }
}

/// Takes the next frames, or silence when there are none. Returns the
/// programme position and whether playback just finished.
fn take(q: &mut Queue, out: &mut [[f32; 2]]) -> (Option<i64>, bool) {
    let mut done = 0;
    let mut ms = None;
    while done < out.len() {
        let Some(b) = q.blocks.front_mut() else { break };
        let n = (b.frames.len() - b.used).min(out.len() - done);
        out[done..done + n].copy_from_slice(&b.frames[b.used..b.used + n]);
        ms = Some(b.ms + (b.used as i64 * 20 / b.frames.len().max(1) as i64));
        b.used += n;
        done += n;
        if b.used == b.frames.len() {
            q.blocks.pop_front();
        }
    }
    q.held -= done.min(q.held);
    out[done..].fill([0.0; 2]);
    (ms, q.ended && q.blocks.is_empty())
}

/// Set by the tests: everything runs, but the sound card only gets silence.
fn quiet() -> bool {
    std::env::var_os("WORDSPLICE_QUIET").is_some()
}

fn consume(shared: &Shared, tell: &Tell) {
    let quiet = quiet();
    let mut told = Instant::now();
    let mut top = [0f32; 2];
    loop {
        {
            // Wait until there is something to play.
            let mut q = lock(&shared.q);
            while !q.quit && !(q.playing && (q.held > 2400 || q.ended)) {
                q = shared.wake.wait_timeout(q, Duration::from_millis(500)).unwrap_or_else(std::sync::PoisonError::into_inner).0;
            }
            if q.quit {
                return;
            }
        }
        let mut last = 0;
        let mut fade = 0f32;
        let result = crate::platform::play(&mut |frames: &mut [[f32; 2]]| {
            let mut q = lock(&shared.q);
            if q.quit || !q.playing {
                return false;
            }
            let (ms, over) = take(&mut q, frames);
            if over {
                q.playing = false;
                q.ended = false;
            }
            drop(q);
            // A soft start, because playback can begin inside a word.
            for f in frames.iter_mut() {
                fade = (fade + 1.0 / 240.0).min(1.0);
                f[0] *= fade;
                f[1] *= fade;
                top = [top[0].max(f[0].abs()), top[1].max(f[1].abs())];
                if quiet {
                    *f = [0.0; 2];
                }
            }
            last = ms.unwrap_or(last);
            if over || told.elapsed() > Duration::from_millis(33) {
                told = Instant::now();
                tell(PlayEvent::At { ms: last, playing: !over, left: gain_to_db(top[0]), right: gain_to_db(top[1]) });
                top = [0.0; 2];
            }
            true
        });
        if let Err(error) = result {
            lock(&shared.q).playing = false;
            tell(PlayEvent::Failed { error });
            tell(PlayEvent::At { ms: last, playing: false, left: -120.0, right: -120.0 });
        }
    }
}
