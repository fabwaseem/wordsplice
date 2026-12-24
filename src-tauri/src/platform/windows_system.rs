// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Disk space, sleep prevention, and native window behaviour.
use std::path::Path;
use std::sync::mpsc::{Sender, channel};

use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows::core::HSTRING;

/// Bytes free for this user on the disk that holds `path`.
pub fn free_space(path: &Path) -> Option<u64> {
    let mut free = 0u64;
    // SAFETY: the out-pointer is valid and the string is null-terminated.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(path.as_os_str()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// Keeps the computer awake until dropped. The screen may still turn off.
pub struct Awake(#[allow(dead_code)] Sender<()>);

pub fn stay_awake() -> Awake {
    let (tx, rx) = channel::<()>();
    std::thread::spawn(move || {
        // The request belongs to this thread and ends with it.
        // SAFETY: no pointers involved.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        let _ = rx.recv();
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    });
    Awake(tx)
}

/// Where Windows keeps its own typefaces. Only read from.
pub fn fonts_dir() -> Option<std::path::PathBuf> {
    Some(Path::new(&std::env::var_os("SystemRoot")?).join("Fonts"))
}
