// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Microphone and system audio through WASAPI.
//!
//! System audio uses process loopback that excludes Wordsplice itself, so
//! playing the edit never ends up in a new recording. Windows
//! versions without it fall back to loopback of the default output.
use std::sync::Arc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde::Serialize;
use wasapi::{
    AudioCaptureClient, AudioClient, DeviceEnumerator, Direction, Handle, SampleType, StreamMode,
    WasapiError, WaveFormat,
};

use crate::core::audio::source::{Capture, Clock, Packet, Source};
use crate::error::{AppError, Result};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputDevice {
    pub id: String,
    pub name: String,
    pub default: bool,
}

/// QueryPerformanceCounter in nanoseconds, the clock WASAPI stamps packets with.
pub fn clock() -> Clock {
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    static FREQ: OnceLock<i64> = OnceLock::new();
    let freq = *FREQ.get_or_init(|| {
        let mut f = 0;
        // SAFETY: writes one i64. Never fails on supported Windows versions.
        let _ = unsafe { QueryPerformanceFrequency(&mut f) };
        f.max(1)
    });
    Arc::new(move || {
        let mut t = 0;
        // SAFETY: writes one i64.
        let _ = unsafe { QueryPerformanceCounter(&mut t) };
        (i128::from(t) * 1_000_000_000 / i128::from(freq)) as i64
    })
}

fn explain(e: &WasapiError, what: &str) -> AppError {
    let text = e.to_string();
    let code = match e {
        WasapiError::Windows(w) => w.code().0 as u32,
        _ => 0,
    };
    tracing::warn!(code = format!("{code:#x}"), %text, what, "wasapi");
    match code {
        0x8007_0005 => AppError::new(
            "mic_blocked",
            format!("Windows is blocking {what}."),
            "Open Windows Settings, Privacy & security, Microphone, and allow desktop apps.",
        ),
        0x8007_0490 => AppError::new(
            "no_device",
            format!("Windows has no device for {what}."),
            "Connect one, or choose it in Windows sound settings.",
        ),
        0x8889_000A => AppError::new(
            "device_busy",
            format!("Another program is using the device for {what} exclusively."),
            "Close that program and try again.",
        ),
        _ => AppError::new(
            "device",
            format!("The connection to {what} was lost."),
            "Wordsplice keeps trying to reconnect.",
        ),
    }
}

fn com() {
    // Per thread. A second call is harmless.
    let _ = wasapi::initialize_mta();
}

/// Lists microphones by name. Does not open or listen to any of them.
pub fn microphones() -> Result<Vec<InputDevice>> {
    com();
    let what = "the microphone";
    let list = || -> std::result::Result<Vec<InputDevice>, WasapiError> {
        let e = DeviceEnumerator::new()?;
        let default = e.get_default_device(Direction::Capture).and_then(|d| d.get_id()).ok();
        let all = e.get_device_collection(Direction::Capture)?;
        let mut out = Vec::new();
        for i in 0..all.get_nbr_devices()? {
            let d = all.get_device_at_index(i)?;
            let id = d.get_id()?;
            out.push(InputDevice {
                name: d.get_friendlyname()?,
                default: default.as_deref() == Some(&id),
                id,
            });
        }
        Ok(out)
    };
    list().map_err(|e| explain(&e, what))
}

pub enum Input {
    /// None follows the Windows default. The second part picks one side of a
    /// two-input sound card, so that two people get a track each.
    Microphone(Option<String>, Option<usize>),
    System,
}

pub struct WasapiSource {
    pub input: Input,
    pub clock: Clock,
}

struct WasapiCapture {
    client: AudioClient,
    capture: AudioCaptureClient,
    event: Handle,
    clock: Clock,
    what: &'static str,
    rate: u32,
    channels: usize,
    side: Option<usize>,
    bytes: Vec<u8>,
}

impl Drop for WasapiCapture {
    fn drop(&mut self) {
        let _ = self.client.stop_stream();
    }
}

impl WasapiSource {
    fn connect(&self) -> std::result::Result<WasapiCapture, WasapiError> {
        let format = WaveFormat::new(32, 32, SampleType::Float, 48_000, 2, None);
        let shared = |buffer_duration_hns| StreamMode::EventsShared { autoconvert: true, buffer_duration_hns };
        let (mut client, mode) = match &self.input {
            Input::Microphone(id, _) => {
                let e = DeviceEnumerator::new()?;
                let device = match id {
                    Some(id) => e.get_device(id)?,
                    None => e.get_default_device(Direction::Capture)?,
                };
                let c = device.get_iaudioclient()?;
                let period = c.get_device_period()?.0;
                (c, shared(period))
            }
            Input::System => {
                match AudioClient::new_application_loopback_client(std::process::id(), false) {
                    Ok(c) => (c, shared(0)),
                    Err(e) => {
                        tracing::warn!(error = %e, "process loopback unavailable, using device loopback");
                        let c = DeviceEnumerator::new()?
                            .get_default_device(Direction::Render)?
                            .get_iaudioclient()?;
                        let period = c.get_device_period()?.0;
                        (c, shared(period))
                    }
                }
            }
        };
        client.initialize_client(&format, Direction::Capture, mode, None)?;
        let event = client.set_get_eventhandle()?;
        let capture = client.get_audiocaptureclient()?;
        client.start_stream()?;
        Ok(WasapiCapture {
            client,
            capture,
            event,
            clock: self.clock.clone(),
            what: self.input.name(),
            rate: 48_000,
            channels: 2,
            side: if let Input::Microphone(_, s) = &self.input { *s } else { None },
            bytes: Vec::new(),
        })
    }
}

impl Input {
    fn name(&self) -> &'static str {
        match self {
            Input::Microphone(..) => "the microphone",
            _ => "system audio",
        }
    }
}

impl Source for WasapiSource {
    fn open(&mut self) -> Result<Box<dyn Capture>> {
        com();
        self.connect()
            .map(|c| Box::new(c) as Box<dyn Capture>)
            .map_err(|e| explain(&e, self.input.name()))
    }
}

impl WasapiCapture {
    fn next(&mut self) -> std::result::Result<Option<Packet>, WasapiError> {
        let frames = self.capture.get_next_packet_size()?.unwrap_or(0) as usize;
        if frames == 0 {
            return Ok(None);
        }
        self.bytes.resize(frames * self.channels * 4, 0);
        let (n, info) = self.capture.read_from_device(&mut self.bytes)?;
        let n = n as usize;
        if n == 0 {
            return Ok(None);
        }
        let frames = self.bytes[..n * self.channels * 4]
            .chunks_exact(self.channels * 4)
            .map(|f| {
                let v = f.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b));
                match self.side {
                    Some(i) => v.clone().nth(i).unwrap_or(0.0),
                    None => v.sum::<f32>() / self.channels as f32,
                }
            })
            .collect();
        let now = (self.clock)();
        let length = n as i64 * 1_000_000_000 / i64::from(self.rate);
        let stamped = info.timestamp as i64 * 100;
        // Some drivers leave the time out or get it wrong; arrival time is close enough.
        let good = !info.flags.timestamp_error && stamped > 0 && (now - stamped).abs() < 2_000_000_000;
        Ok(Some(Packet {
            at_ns: if good { stamped } else { now - length },
            rate: self.rate,
            frames,
        }))
    }
}

impl Capture for WasapiCapture {
    fn read(&mut self, timeout: Duration) -> Result<Option<Packet>> {
        let until = Instant::now() + timeout;
        loop {
            match self.next() {
                Ok(Some(p)) => return Ok(Some(p)),
                Ok(None) => {}
                Err(e) => return Err(explain(&e, self.what)),
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            // A timeout is normal: loopback is silent when nothing plays.
            let _ = self.event.wait_for_event(left.as_millis().max(1) as u32);
        }
    }
}

/// Plays on the default output until `fill` returns false. It is given as many
/// frames as the sound card has room for.
pub fn play(fill: &mut dyn FnMut(&mut [[f32; 2]]) -> bool) -> Result<()> {
    com();
    let mut run = || -> std::result::Result<(), WasapiError> {
        let device = DeviceEnumerator::new()?.get_default_device(Direction::Render)?;
        let mut client = device.get_iaudioclient()?;
        let format = WaveFormat::new(32, 32, SampleType::Float, 48_000, 2, None);
        let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: 400_000 };
        client.initialize_client(&format, Direction::Render, mode, None)?;
        let event = client.set_get_eventhandle()?;
        let render = client.get_audiorenderclient()?;
        let mut bytes = Vec::new();
        let mut frames: Vec<[f32; 2]> = Vec::new();
        let mut started = false;
        loop {
            let room = client.get_available_space_in_frames()? as usize;
            if room > 0 {
                frames.resize(room, [0.0; 2]);
                if !fill(&mut frames) {
                    break;
                }
                bytes.clear();
                bytes.extend(frames.iter().flatten().flat_map(|x| x.to_le_bytes()));
                render.write_to_device(&bytes, None)?;
            }
            if !started {
                client.start_stream()?;
                started = true;
            }
            event.wait_for_event(1000)?;
        }
        client.stop_stream()
    };
    run().map_err(|e| {
        let mut e = explain(&e, "sound output");
        if e.code == "device" {
            e = AppError::new("output", "Windows could not play the sound.", "Check that speakers or headphones are connected, then press Play again.");
        }
        e
    })
}
