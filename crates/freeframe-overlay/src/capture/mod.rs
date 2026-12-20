//! Window capture. Each platform pushes the newest frame into [`Shared`].
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
pub use x11::{active_window, list_windows, start, window_info};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::{active_window, list_windows, start, window_info};

#[cfg(not(any(target_os = "linux", windows)))]
mod unsupported;
#[cfg(not(any(target_os = "linux", windows)))]
pub use unsupported::{active_window, list_windows, start, window_info};

/// One captured frame, 4 bytes per pixel in B, G, R, X order.
pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub data: Vec<u8>,
}

/// A window that can be captured.
#[derive(Debug, Clone)]
pub struct Target {
    /// X11 window id or Windows HWND.
    pub id: u64,
    pub title: String,
    /// Position and size of the window's content on the desktop.
    pub rect: (i32, i32, u32, u32),
}

#[derive(Default)]
pub struct Shared {
    slot: Mutex<Option<CapturedFrame>>,
    pub closed: AtomicBool,
    pub stop: AtomicBool,
    pub frames: AtomicU64,
    pub error: Mutex<Option<String>>,
}

impl Shared {
    pub fn new() -> Arc<Shared> {
        Arc::new(Shared::default())
    }

    /// Replaces any frame the presenter hasn't taken yet.
    pub fn publish(&self, frame: CapturedFrame) {
        *self.slot.lock().unwrap() = Some(frame);
        self.frames.fetch_add(1, Ordering::Relaxed);
    }

    pub fn take(&self) -> Option<CapturedFrame> {
        self.slot.lock().unwrap().take()
    }

    #[allow(dead_code)]
    pub fn fail(&self, msg: String) {
        *self.error.lock().unwrap() = Some(msg);
        self.closed.store(true, Ordering::Relaxed);
    }
}
