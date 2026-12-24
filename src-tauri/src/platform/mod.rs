// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Operating-system code. Everything the app needs is behind these functions,
//! so macOS and Linux can be added without touching the rest.
pub mod fixture;
#[cfg(windows)]
mod windows_audio;
#[cfg(windows)]
pub mod windows_encode;
#[cfg(windows)]
pub mod windows_media;
#[cfg(windows)]
mod windows_system;
#[cfg(windows)]
pub mod windows_window;

#[cfg(windows)]
pub use windows_audio::*;
#[cfg(windows)]
pub use windows_system::*;

/// Renames a file that was just written. Virus scanners and search indexers
/// open new files for a moment, and Windows refuses to rename them until then.
pub fn move_into_place(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(4);
    loop {
        match std::fs::rename(from, to) {
            // Access denied, and the two ways of saying "in use".
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32 | 33)) && std::time::Instant::now() < end => {
                std::thread::sleep(std::time::Duration::from_millis(60));
            }
            r => return r,
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn a_file_that_is_held_for_a_moment_is_still_moved() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.part"), dir.path().join("a.wav"));
        std::fs::write(&a, b"sound").unwrap();
        // Opened as a scanner might: nobody else may rename it.
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&a).unwrap();
        assert!(std::fs::rename(&a, &b).is_err());
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(250));
            drop(held);
        });
        super::move_into_place(&a, &b).unwrap();
        t.join().unwrap();
        assert_eq!(std::fs::read(&b).unwrap(), b"sound");
    }
}
