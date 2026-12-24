// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

use serde::Serialize;

/// Every failure that can reach the user: a plain sentence plus the next step.
#[derive(Debug, Clone, Serialize, thiserror::Error)]
#[error("{message}")]
pub struct AppError {
    pub code: &'static str,
    pub message: String,
    pub hint: String,
}

pub type Result<T, E = AppError> = std::result::Result<T, E>;

impl AppError {
    pub fn new(code: &'static str, message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            hint: hint.into(),
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid", message, "Check the value and try again.")
    }

    pub fn not_found(what: &str) -> Self {
        Self::new(
            "not_found",
            format!("That {what} no longer exists."),
            "It may have been deleted. Go back to your projects and pick another.",
        )
    }

    pub fn cancelled() -> Self {
        Self::new("cancelled", "Stopped.", "Start it again whenever you like.")
    }

    pub fn is_cancelled(&self) -> bool {
        self.code == "cancelled"
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        tracing::error!(error = %e, "io");
        use std::io::ErrorKind::*;
        match e.kind() {
            StorageFull => Self::new(
                "disk_full",
                "The disk is full.",
                "Free some space, then try again. Anything already saved is safe.",
            ),
            PermissionDenied => Self::new(
                "denied",
                "Windows did not allow access to that file.",
                "Close other programs that may be using it, or choose another folder.",
            ),
            NotFound => Self::new(
                "file_missing",
                "That file could not be found.",
                "It may have been moved or deleted outside Wordsplice.",
            ),
            _ => Self::new(
                "io",
                format!("A file could not be read or written ({e})."),
                "Try again. If it keeps happening, check the disk in Windows.",
            ),
        }
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        tracing::error!(error = %e, "database");
        match e {
            rusqlite::Error::QueryReturnedNoRows => Self::not_found("item"),
            _ => Self::new(
                "database",
                "The library could not be read or saved.",
                "Restart Wordsplice. If it keeps happening, check that the data folder is available.",
            ),
        }
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        tracing::error!(error = %e, "json");
        Self::new(
            "data",
            "Some saved data could not be read.",
            "Try again. If it keeps happening, restart Wordsplice.",
        )
    }
}
