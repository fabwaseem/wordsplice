// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Native touches for the custom title bar.
//!
//! Windows 11 shows its snap layouts only over something that reports itself as
//! a maximise button. A nearly invisible child window sits on ours, reports
//! that, and passes clicks and hover back to the page.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

static BUTTON: AtomicIsize = AtomicIsize::new(0);
static HOVER: AtomicBool = AtomicBool::new(false);
static ON_HOVER: OnceLock<Box<dyn Fn(bool) + Send + Sync>> = OnceLock::new();

fn hover(on: bool) {
    if HOVER.swap(on, Ordering::SeqCst) != on
        && let Some(f) = ON_HOVER.get()
    {
        f(on);
    }
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTMAXBUTTON as isize),
        WM_NCMOUSEMOVE => {
            hover(true);
            let mut t = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE | TME_NONCLIENT,
                hwndTrack: h,
                dwHoverTime: 0,
            };
            // SAFETY: `t` is a valid, fully initialised struct.
            let _ = unsafe { TrackMouseEvent(&mut t) };
            LRESULT(0)
        }
        WM_NCMOUSELEAVE | WM_MOUSELEAVE => {
            hover(false);
            LRESULT(0)
        }
        // Swallowed, or Windows would draw its own old-style button.
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => LRESULT(0),
        WM_NCLBUTTONUP => {
            // SAFETY: plain window calls on our own parent window.
            unsafe {
                if let Ok(top) = GetParent(h) {
                    let to = if IsZoomed(top).as_bool() { SW_RESTORE } else { SW_MAXIMIZE };
                    let _ = ShowWindow(top, to);
                }
            }
            LRESULT(0)
        }
        // SAFETY: default handling with the arguments we were given.
        _ => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}

/// Places the overlay, in physical pixels relative to the window's client area.
/// Call on the window's own thread.
pub fn place_max_button(parent: isize, x: i32, y: i32, width: i32, height: i32, on_hover: impl Fn(bool) + Send + Sync + 'static) {
    let _ = ON_HOVER.set(Box::new(on_hover));
    let parent = HWND(parent as *mut _);
    let existing = BUTTON.load(Ordering::SeqCst);
    // SAFETY: standard window creation. The class and procedure live as long as
    // the program, and `parent` is our main window.
    unsafe {
        let h = if existing != 0 {
            HWND(existing as *mut _)
        } else {
            let Ok(module) = GetModuleHandleW(None) else { return };
            let class = WNDCLASSW { lpfnWndProc: Some(proc), hInstance: module.into(), lpszClassName: w!("WordspliceMaxButton"), ..Default::default() };
            RegisterClassW(&class);
            let h = match CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOPARENTNOTIFY,
                w!("WordspliceMaxButton"),
                w!(""),
                WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
                x, y, width, height,
                Some(parent), None, Some(module.into()), None,
            ) {
                Ok(h) => h,
                Err(e) => {
                    tracing::warn!(error = %e, "no snap layouts on the maximise button");
                    return;
                }
            };
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA);
            BUTTON.store(h.0 as isize, Ordering::SeqCst);
            h
        };
        let _ = SetWindowPos(h, Some(HWND_TOP), x, y, width, height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}
