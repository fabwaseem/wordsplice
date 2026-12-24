// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Where the library lives.
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::App;
use crate::error::{AppError, Result};

#[derive(Serialize, Deserialize)]
struct Location {
    path: PathBuf,
}

/// The data folder, honouring a move the user made. `config` is a fixed folder.
pub fn data_root(config: &Path, default: &Path) -> PathBuf {
    if let Some(p) = std::env::var_os("WORDSPLICE_DATA_DIR") {
        return p.into();
    }
    std::fs::read(config.join("location.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Location>(&b).ok())
        .map_or_else(|| default.to_path_buf(), |l| l.path)
}

pub fn size(dir: &Path) -> u64 {
    std::fs::read_dir(dir).map_or(0, |d| {
        d.filter_map(std::result::Result::ok)
            .map(|e| match e.metadata() {
                Ok(m) if m.is_dir() => size(&e.path()),
                Ok(m) => m.len(),
                Err(_) => 0,
            })
            .sum()
    })
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let dst = to.join(e.file_name());
        if e.file_type()?.is_dir() { copy_tree(&e.path(), &dst)? } else { std::fs::copy(e.path(), dst).map(|_| ())? }
    }
    Ok(())
}

impl App {
    /// Copies the library to another folder and uses it from the next start.
    /// The old folder is left alone.
    pub fn move_to(&self, config: &Path, parent: &Path) -> Result<PathBuf> {
        let to = parent.join("Wordsplice library");
        if to.exists() {
            return Err(AppError::new("exists", "That folder already holds a Wordsplice library.", "Choose another folder, or rename the old one first."));
        }
        if to.starts_with(&self.root) {
            return Err(AppError::invalid("Choose a folder outside the current library."));
        }
        if crate::platform::free_space(parent).is_some_and(|f| f < size(&self.root) + 200_000_000) {
            return Err(AppError::new("disk_full", "There is not enough space on that disk.", "Free some space or choose another disk."));
        }
        let work = || -> Result<()> {
            for d in ["projects", "models"] {
                copy_tree(&self.root.join(d), &to.join(d))?;
            }
            self.db.backup_to(&to.join("wordsplice.db"))?;
            std::fs::create_dir_all(config)?;
            Ok(std::fs::write(config.join("location.json"), serde_json::to_vec(&Location { path: to.clone() })?)?)
        };
        if let Err(e) = work() {
            let _ = std::fs::remove_dir_all(&to);
            return Err(e);
        }
        Ok(to)
    }
}
