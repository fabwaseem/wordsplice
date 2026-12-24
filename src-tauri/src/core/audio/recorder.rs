// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Records several tracks to disk at the same time.
//!
//! One thread per device only reads packets. A single writer thread owns the
//! timeline and every file, so the tracks can never disagree about time.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serde::Serialize;

use super::align::Aligner;
use super::source::{Clock, Packet, Source};
use super::timeline::Timeline;
use super::wav::WavWriter;
use super::{RATE, samples_to_ms};
use crate::error::{AppError, Result};

/// A quiet track is padded once it falls this far behind.
const LAG: u64 = RATE as u64;
const LEVEL_EVERY: usize = RATE as usize / 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TrackState {
    Connecting,
    Live,
    Reconnecting,
    Off,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Event {
    Level { track: usize, peak: f32, rms: f32 },
    Track { track: usize, state: TrackState, message: Option<String> },
    Slept,
    /// Writing failed. The recording has stopped; what was saved is intact.
    Failed { error: AppError },
}

/// Receives aligned 48 kHz samples as they are written, for the live draft.
pub type Tap = Box<dyn FnMut(usize, &[f32]) + Send>;
pub type OnEvent = Arc<dyn Fn(Event) + Send + Sync>;

pub struct TrackInput {
    pub path: PathBuf,
    pub source: Option<Box<dyn Source>>,
}

struct Shared {
    timeline: Mutex<Timeline>,
    stop: AtomicBool,
    failed: AtomicBool,
}

pub struct Recorder {
    shared: Arc<Shared>,
    clock: Clock,
    writer: Option<JoinHandle<Result<u64>>>,
    readers: Vec<JoinHandle<()>>,
}

impl Recorder {
    pub fn start(
        tracks: Vec<TrackInput>,
        clock: Clock,
        mut tap: Tap,
        on_event: OnEvent,
    ) -> Result<Self> {
        let mut outs = Vec::new();
        for t in &tracks {
            outs.push(TrackOut::create(&t.path)?);
        }
        let shared = Arc::new(Shared {
            timeline: Mutex::new(Timeline::start(clock())),
            stop: AtomicBool::new(false),
            failed: AtomicBool::new(false),
        });
        let (tx, rx) = channel::<(usize, Packet)>();
        let mut readers = Vec::new();
        for (i, t) in tracks.into_iter().enumerate() {
            let Some(source) = t.source else {
                on_event(Event::Track {
                    track: i,
                    state: TrackState::Off,
                    message: None,
                });
                continue;
            };
            let (tx, shared, on_event) = (tx.clone(), shared.clone(), on_event.clone());
            readers.push(
                std::thread::Builder::new()
                    .name(format!("capture-{i}"))
                    .spawn(move || read_loop(i, source, &tx, &shared, &on_event))?,
            );
        }
        drop(tx);
        let writer = {
            let (shared, clock) = (shared.clone(), clock.clone());
            std::thread::Builder::new()
                .name("audio-writer".into())
                .spawn(move || {
                    let r = write_loop(&mut outs, &rx, &shared, &clock, &mut tap, &on_event);
                    if let Err(e) = &r {
                        shared.failed.store(true, Ordering::SeqCst);
                        shared.stop.store(true, Ordering::SeqCst);
                        on_event(Event::Failed { error: e.clone() });
                    }
                    r
                })?
        };
        Ok(Self {
            shared,
            clock,
            writer: Some(writer),
            readers,
        })
    }

    fn timeline(&self) -> std::sync::MutexGuard<'_, Timeline> {
        self.shared
            .timeline
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn pause(&self) {
        let now = (self.clock)();
        self.timeline().pause(now);
    }

    pub fn resume(&self) {
        let now = (self.clock)();
        self.timeline().resume(now);
    }

    pub fn is_paused(&self) -> bool {
        self.timeline().is_paused()
    }

    pub fn has_failed(&self) -> bool {
        self.shared.failed.load(Ordering::SeqCst)
    }

    pub fn elapsed_ms(&self) -> i64 {
        let now = (self.clock)();
        self.timeline().elapsed(now) / 1_000_000
    }

    /// Finishes every file and returns the length in milliseconds.
    pub fn stop(mut self) -> Result<i64> {
        self.shared.stop.store(true, Ordering::SeqCst);
        for r in self.readers.drain(..) {
            let _ = r.join();
        }
        match self.writer.take().map(JoinHandle::join) {
            Some(Ok(r)) => r.map(|n| samples_to_ms(n, RATE)),
            _ => Err(AppError::new(
                "recorder",
                "The recording stopped unexpectedly.",
                "Restart Wordsplice. The audio saved so far will be recovered.",
            )),
        }
    }
}

fn read_loop(
    track: usize,
    mut source: Box<dyn Source>,
    tx: &Sender<(usize, Packet)>,
    shared: &Shared,
    on_event: &OnEvent,
) {
    let state = |state, message| {
        on_event(Event::Track {
            track,
            state,
            message,
        });
    };
    let stopping = || shared.stop.load(Ordering::SeqCst);
    let mut live_before = false;
    state(TrackState::Connecting, None);
    while !stopping() {
        let error = match source.open() {
            Ok(mut capture) => {
                state(TrackState::Live, None);
                live_before = true;
                loop {
                    if stopping() {
                        return;
                    }
                    match capture.read(Duration::from_millis(100)) {
                        Ok(Some(p)) => {
                            if tx.send((track, p)).is_err() {
                                return;
                            }
                        }
                        Ok(None) => {}
                        Err(e) => break e,
                    }
                }
            }
            Err(e) => e,
        };
        tracing::warn!(track, %error, "capture lost");
        let phase = if live_before {
            TrackState::Reconnecting
        } else {
            TrackState::Connecting
        };
        state(phase, Some(format!("{} {}", error.message, error.hint)));
        for _ in 0..10 {
            if stopping() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

struct TrackOut {
    wav: WavWriter,
    align: Option<Aligner>,
    fresh: Vec<f32>,
    meter: Vec<f32>,
}

impl TrackOut {
    fn create(path: &Path) -> Result<Self> {
        Ok(Self {
            wav: WavWriter::create(path, 1)?,
            align: None,
            fresh: Vec::new(),
            meter: Vec::new(),
        })
    }

    fn write_fresh(&mut self, track: usize, tap: &mut Tap, on_event: &OnEvent) -> Result<()> {
        if self.fresh.is_empty() {
            return Ok(());
        }
        self.wav.write(&self.fresh)?;
        tap(track, &self.fresh);
        self.meter.extend_from_slice(&self.fresh);
        self.fresh.clear();
        if self.meter.len() >= LEVEL_EVERY {
            let peak = self.meter.iter().fold(0f32, |m, v| m.max(v.abs()));
            let rms = (self.meter.iter().map(|v| v * v).sum::<f32>() / self.meter.len() as f32).sqrt();
            on_event(Event::Level { track, peak, rms });
            self.meter.clear();
        }
        Ok(())
    }

    fn aligner(&mut self) -> &mut Aligner {
        self.align.get_or_insert_with(|| Aligner::new(RATE))
    }
}

fn write_loop(
    outs: &mut [TrackOut],
    rx: &Receiver<(usize, Packet)>,
    shared: &Shared,
    clock: &Clock,
    tap: &mut Tap,
    on_event: &OnEvent,
) -> Result<u64> {
    let lock = || {
        shared
            .timeline
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let to_samples = |ns: i64| (ns.max(0) as u128 * u128::from(RATE) / 1_000_000_000) as u64;
    let mut stopped_at = None;
    loop {
        let msg = rx.recv_timeout(Duration::from_millis(50));
        let now = clock();
        if shared.stop.load(Ordering::SeqCst) && stopped_at.is_none() {
            lock().pause(now);
            stopped_at = Some(now);
        }
        match msg {
            Ok((track, p)) => {
                let at = lock().map(p.at_ns);
                if let (Some(at), Some(out)) = (at, outs.get_mut(track)) {
                    let mut fresh = std::mem::take(&mut out.fresh);
                    out.align
                        .get_or_insert_with(|| Aligner::new(p.rate))
                        .push(at, p.rate, &p.frames, &mut fresh);
                    out.fresh = fresh;
                    out.write_fresh(track, tap, on_event)?;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if stopped_at.is_some() {
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => {
                if stopped_at.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        let behind = {
            let mut t = lock();
            if stopped_at.is_none() && t.tick(now) {
                on_event(Event::Slept);
            }
            to_samples(t.elapsed(now)).saturating_sub(LAG)
        };
        for (i, out) in outs.iter_mut().enumerate() {
            if out.wav.frames() < behind {
                let mut fresh = std::mem::take(&mut out.fresh);
                let a = out.aligner();
                a.flush(&mut fresh);
                a.silence_until(behind, &mut fresh);
                out.fresh = fresh;
                out.write_fresh(i, tap, on_event)?;
            }
        }
    }
    let end = to_samples(lock().elapsed(stopped_at.unwrap_or_else(|| clock())));
    let mut longest = end;
    for (i, out) in outs.iter_mut().enumerate() {
        let mut fresh = std::mem::take(&mut out.fresh);
        out.aligner().flush(&mut fresh);
        out.fresh = fresh;
        out.write_fresh(i, tap, on_event)?;
        longest = longest.max(out.wav.frames());
    }
    // A device can run a few samples past the end. Make the tracks equal.
    for (i, out) in outs.iter_mut().enumerate() {
        let mut fresh = std::mem::take(&mut out.fresh);
        out.aligner().silence_until(longest, &mut fresh);
        out.fresh = fresh;
        out.write_fresh(i, tap, on_event)?;
        out.wav.sync()?;
    }
    Ok(longest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::audio::source::Capture;
    use crate::core::audio::wav::WavReader;
    use std::time::Instant;

    /// A device that plays a constant value and can fail part-way.
    struct Fake {
        value: f32,
        rate: u32,
        clock: Clock,
        fail_after: Option<u32>,
    }
    struct FakeCapture {
        value: f32,
        rate: u32,
        clock: Clock,
        left: Option<u32>,
        next: i64,
    }
    impl Source for Fake {
        fn open(&mut self) -> Result<Box<dyn Capture>> {
            Ok(Box::new(FakeCapture {
                value: self.value,
                rate: self.rate,
                clock: self.clock.clone(),
                left: self.fail_after.take(),
                next: (self.clock)(),
            }))
        }
    }
    impl Capture for FakeCapture {
        fn read(&mut self, _: Duration) -> Result<Option<Packet>> {
            if let Some(n) = &mut self.left {
                if *n == 0 {
                    return Err(AppError::invalid("unplugged"));
                }
                *n -= 1;
            }
            let wait = self.next + 10_000_000 - (self.clock)();
            if wait > 0 {
                std::thread::sleep(Duration::from_nanos(wait as u64));
            }
            let p = Packet {
                at_ns: self.next,
                rate: self.rate,
                frames: vec![self.value; self.rate as usize / 100],
            };
            self.next += 10_000_000;
            Ok(Some(p))
        }
    }

    fn clock() -> Clock {
        let t = Instant::now();
        Arc::new(move || t.elapsed().as_nanos() as i64)
    }

    #[test]
    fn records_two_tracks_through_unplug_and_pause() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
        let c = clock();
        let events = Arc::new(Mutex::new(Vec::new()));
        let ev = events.clone();
        let fake = |value, rate, fail_after| {
            Some(Box::new(Fake {
                value,
                rate,
                clock: c.clone(),
                fail_after,
            }) as Box<dyn Source>)
        };
        let r = Recorder::start(
            vec![
                TrackInput { path: a.clone(), source: fake(0.5, 48000, Some(50)) },
                TrackInput { path: b.clone(), source: fake(0.25, 44100, None) },
            ],
            c.clone(),
            Box::new(|_, _| {}),
            Arc::new(move |e| ev.lock().unwrap().push(e)),
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(2500));
        r.pause();
        let at = r.elapsed_ms();
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(r.elapsed_ms(), at);
        r.resume();
        std::thread::sleep(Duration::from_millis(500));
        let ms = r.stop().unwrap();
        assert!((ms - at - 500).abs() < 120, "{ms} vs {at}");
        let (mut ra, mut rb) = (WavReader::open(&a).unwrap(), WavReader::open(&b).unwrap());
        assert_eq!(ra.len(), rb.len());
        let mid = |r: &mut WavReader, ms: i64| r.read_vec(ms * 48, 1).unwrap()[0];
        assert!((mid(&mut ra, 250) - 0.5).abs() < 0.01);
        assert_eq!(mid(&mut ra, 1000), 0.0, "silence while unplugged");
        assert!((mid(&mut ra, 2200) - 0.5).abs() < 0.01, "back after reconnect");
        assert!((mid(&mut rb, 1000) - 0.25).abs() < 0.01);
        assert!(events.lock().unwrap().iter().any(|e| matches!(
            e,
            Event::Track { state: TrackState::Reconnecting, .. }
        )));
    }

    #[test]
    fn a_silent_device_still_gives_equal_tracks() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
        let c = clock();
        let r = Recorder::start(
            vec![
                TrackInput {
                    path: a.clone(),
                    source: Some(Box::new(Fake { value: 0.5, rate: 48000, clock: c.clone(), fail_after: None })),
                },
                TrackInput { path: b.clone(), source: None },
            ],
            c,
            Box::new(|_, _| {}),
            Arc::new(|_| {}),
        )
        .unwrap();
        std::thread::sleep(Duration::from_millis(1600));
        let ms = r.stop().unwrap();
        assert!((ms - 1600).abs() < 150, "{ms}");
        assert_eq!(WavReader::open(&a).unwrap().len(), WavReader::open(&b).unwrap().len());
    }
}
