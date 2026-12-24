// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! A thin, safe layer over whisper.cpp.
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use whisper_rs::{
    DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext,
    WhisperContextParameters, WhisperState,
};

use crate::core::audio::{SPEECH_RATE as RATE, samples_to_ms};
use crate::error::{AppError, Result};

/// Quiet put before the audio: 300 ms.
const LEAD: usize = RATE as usize * 3 / 10;

/// A word with times relative to the audio that was passed in.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub p: f32,
    /// Chance that the start and the end lie somewhere else.
    pub d: [f32; 2],
}

#[derive(Clone, Copy)]
pub struct Options<'a> {
    /// None detects the language.
    pub language: Option<&'a str>,
    pub prompt: &'a str,
    pub threads: usize,
    /// Slower and more accurate.
    pub careful: bool,
}

pub struct Engine {
    ctx: WhisperContext,
    state: WhisperState,
    /// How late this model marks the start of a word.
    late_ms: i64,
}

pub fn cpu_supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        is_x86_feature_detected!("avx2")
            && is_x86_feature_detected!("fma")
            && is_x86_feature_detected!("f16c")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        true
    }
}

fn preset(model: &str) -> Option<DtwModelPreset> {
    Some(match model {
        "tiny.en" => DtwModelPreset::TinyEn,
        "tiny" => DtwModelPreset::Tiny,
        "base.en" => DtwModelPreset::BaseEn,
        "base" => DtwModelPreset::Base,
        "small.en" => DtwModelPreset::SmallEn,
        "small" => DtwModelPreset::Small,
        "medium.en" => DtwModelPreset::MediumEn,
        "medium" => DtwModelPreset::Medium,
        "large-v3-turbo" => DtwModelPreset::LargeV3Turbo,
        _ => return None,
    })
}

unsafe extern "C" fn should_abort(flag: *mut c_void) -> bool {
    // SAFETY: `flag` is the AtomicBool borrowed for the whole `full` call below.
    unsafe { &*(flag as *const AtomicBool) }.load(Ordering::Relaxed)
}

fn failed(e: impl std::fmt::Display) -> AppError {
    tracing::error!(error = %e, "speech engine");
    AppError::new(
        "speech",
        "The speech model could not process this audio.",
        "Try again, or choose a different model in Settings.",
    )
}

impl Engine {
    /// `family` is the model name without quantisation, such as "small.en".
    pub fn load(path: &Path, family: &str) -> Result<Self> {
        if !cpu_supported() {
            return Err(AppError::new(
                "cpu",
                "This computer's processor is too old for local transcription.",
                "Recording, music and export still work. Transcription needs a processor with AVX2.",
            ));
        }
        static HOOK: std::sync::Once = std::sync::Once::new();
        HOOK.call_once(whisper_rs::install_logging_hooks);
        let mut params = WhisperContextParameters::default();
        if let Some(model_preset) = preset(family) {
            params.dtw_parameters = DtwParameters {
                mode: DtwMode::ModelPreset { model_preset },
                ..Default::default()
            };
        }
        let ctx = WhisperContext::new_with_params(path, params).map_err(|e| {
            tracing::error!(error = %e, "model load");
            AppError::new(
                "model",
                "The speech model could not be opened.",
                "Remove it in Settings, Speech models, then download it again.",
            )
        })?;
        let state = ctx.create_state().map_err(failed)?;
        // Measured by tests/speech.rs against speech with known word times.
        let late_ms = if family.starts_with("small") { 190 } else { 130 };
        Ok(Self { ctx, state, late_ms })
    }

    pub fn is_multilingual(&self) -> bool {
        self.ctx.is_multilingual()
    }

    /// Transcribes up to 30 seconds of 16 kHz audio.
    pub fn hear(&mut self, audio: &[f32], opt: &Options, cancel: &AtomicBool) -> Result<Vec<Heard>> {
        let strategy = if opt.careful {
            SamplingStrategy::BeamSearch {
                beam_size: 5,
                patience: -1.0,
            }
        } else {
            SamplingStrategy::Greedy { best_of: 1 }
        };
        let mut p = FullParams::new(strategy);
        let multilingual = self.ctx.is_multilingual();
        p.set_language(if multilingual { opt.language.or(Some("auto")) } else { Some("en") });
        p.set_n_threads(opt.threads.max(1) as i32);
        p.set_no_context(true);
        p.set_token_timestamps(true);
        p.set_suppress_blank(true);
        p.set_suppress_nst(true);
        // With timestamp tokens the model may jump over whole sentences. Word
        // times come from its attention instead.
        p.set_no_timestamps(true);
        p.set_print_progress(false);
        p.set_print_realtime(false);
        p.set_print_special(false);
        p.set_print_timestamps(false);
        if !opt.prompt.is_empty() {
            p.set_initial_prompt(&opt.prompt.replace('\0', " "));
        }
        // whisper-rs 0.16's safe abort callback casts to the wrong type, so the
        // raw one is used. `cancel` outlives the call.
        // SAFETY: the callback only reads the flag while `full` is running.
        unsafe {
            p.set_abort_callback(Some(should_abort));
            p.set_abort_callback_user_data(std::ptr::from_ref(cancel) as *mut c_void);
        }

        // Speech right at the start can lose its first word, and very short
        // clips are ignored, so give the model a moment of quiet on both sides.
        let mut padded = vec![0.0; LEAD];
        padded.extend_from_slice(audio);
        padded.resize(padded.len().max(RATE as usize * 11 / 10), 0.0);
        let result = self.state.full(p, &padded);
        if cancel.load(Ordering::SeqCst) {
            return Err(AppError::cancelled());
        }
        result.map_err(failed)?;
        let limit = (audio.len() as i64 * 1000) / i64::from(RATE);
        Ok(self.words(limit))
    }

    fn words(&self, limit_ms: i64) -> Vec<Heard> {
        let eot = self.ctx.token_eot();
        let mut words: Vec<(Vec<u8>, i64, i64, f32, u32)> = Vec::new();
        for seg in self.state.as_iter() {
            if seg.no_speech_probability() > 0.8 {
                continue;
            }
            let mut fresh = true;
            for i in 0..seg.n_tokens() {
                let Some(tok) = seg.get_token(i) else { continue };
                let Ok(bytes) = tok.to_bytes() else { continue };
                if tok.token_id() >= eot || bytes.is_empty() {
                    continue;
                }
                let d = tok.token_data();
                let lead = samples_to_ms(LEAD as u64, RATE);
                let at = if d.t_dtw >= 0 { d.t_dtw * 10 - self.late_ms } else { d.t0 * 10 } - lead;
                let end = if d.t_dtw >= 0 { at } else { d.t1 * 10 - lead };
                let starts = fresh || bytes[0] == b' ' || words.is_empty();
                fresh = false;
                if starts {
                    words.push((bytes.to_vec(), at, end, d.p, 1));
                } else if let Some(w) = words.last_mut() {
                    w.0.extend_from_slice(bytes);
                    w.2 = w.2.max(end);
                    w.3 += d.p;
                    w.4 += 1;
                }
            }
        }
        let mut out: Vec<Heard> = words
            .into_iter()
            .filter_map(|(b, s, e, p, n)| {
                let text = String::from_utf8_lossy(&b).trim().to_string();
                (!text.is_empty()).then(|| Heard {
                    text,
                    start_ms: s.clamp(0, limit_ms),
                    end_ms: e.clamp(0, limit_ms),
                    p: p / n as f32,
                    d: [0.0; 2],
                })
            })
            .collect();
        // Times must never run backwards, and each word lasts until the next.
        for i in 1..out.len() {
            out[i].start_ms = out[i].start_ms.max(out[i - 1].start_ms);
        }
        for i in 0..out.len() {
            let next = out.get(i + 1).map_or(limit_ms, |w| w.start_ms);
            let longest = out[i].start_ms + 120 + 90 * out[i].text.chars().count() as i64;
            let s = out[i].start_ms;
            out[i].end_ms = out[i].end_ms.max(next.min(longest)).min(next.max(s)).max(s);
        }
        out
    }
}
