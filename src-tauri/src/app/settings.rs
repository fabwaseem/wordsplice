// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Preferences.
use serde::{Deserialize, Serialize};

use crate::core::tidy;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// light, dark or system
    pub theme: String,
    /// Two letters, or auto.
    pub language: String,
    /// A model id, or empty for the best one installed.
    pub model: String,
    /// Names and terms the speech model should know.
    pub names: String,
    pub text_size: u8,
    pub tidy: tidy::Options,
    pub export_format: String,
    pub export_kbps: u32,
    pub export_mono: bool,
    /// The microphone used last.
    pub mic: Option<String>,
    pub skip_welcome: bool,
    /// Ask about more joins, so that fewer bad ones are missed.
    pub strict: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            language: "en".into(),
            model: String::new(),
            names: String::new(),
            text_size: 17,
            tidy: tidy::Options::default(),
            export_format: "mp3".into(),
            export_kbps: 128,
            export_mono: false,
            mic: None,
            skip_welcome: false,
            strict: false,
        }
    }
}
