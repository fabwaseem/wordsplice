// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! What the window may ask for. Each command checks its arguments and hands on.
pub mod files;
pub mod library;
pub mod sound;
pub mod system;

use std::sync::Arc;

use crate::app::App;

pub type State<'a> = tauri::State<'a, Arc<App>>;
