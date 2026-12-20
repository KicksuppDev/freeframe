//! Windows 11 window capture with the Windows Graphics Capture API, through
//! the `windows-capture` crate (MIT licence).
//!
//! Frames are copied to the CPU and uploaded again; a later version can
//! share the D3D11 texture with wgpu directly to save that copy.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{CapturedFrame, Shared, Target};
use anyhow::{anyhow, Result};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use windows_capture::capture::{Context, GraphicsCaptureApiHandler};
use windows_capture::frame::Frame;
use windows_capture::graphics_capture_api::InternalCaptureControl;
use windows_capture::settings::{
    ColorFormat, CursorCaptureSettings, DirtyRegionSettings, DrawBorderSettings, MinimumUpdateIntervalSettings,
    SecondaryWindowSettings, Settings,
};
use windows_capture::window::Window;

fn to_target(w: &Window) -> Option<Target> {
    let rect = w.rect().ok()?;
    let title = w.title().ok()?;
    if title.is_empty() {
        return None;
    }
    Some(Target {
        id: w.as_raw_hwnd() as usize as u64,
        title,
        rect: (rect.left, rect.top, (rect.right - rect.left).max(0) as u32, (rect.bottom - rect.top).max(0) as u32),
    })
}

pub fn list_windows() -> Result<Vec<Target>> {
    let windows = Window::enumerate().map_err(|e| anyhow!("could not list windows: {e}"))?;
    Ok(windows.iter().filter(|w| w.is_valid()).filter_map(to_target).collect())
}

pub fn window_info(id: u64) -> Result<Target> {
    let w = Window::from_raw_hwnd(id as usize as *mut std::ffi::c_void);
    if !w.is_valid() {
        return Err(anyhow!("that window is gone"));
    }
    to_target(&w).ok_or_else(|| anyhow!("that window has no title"))
}

pub fn active_window() -> Result<Target> {
    let w = Window::foreground().map_err(|e| anyhow!("no foreground window: {e}"))?;
    to_target(&w).ok_or_else(|| anyhow!("the foreground window has no title"))
}

struct Handler {
    shared: Arc<Shared>,
}

impl GraphicsCaptureApiHandler for Handler {
    type Flags = Arc<Shared>;
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn new(ctx: Context<Self::Flags>) -> Result<Self, Self::Error> {
        Ok(Handler { shared: ctx.flags })
    }

    fn on_frame_arrived(&mut self, frame: &mut Frame, control: InternalCaptureControl) -> Result<(), Self::Error> {
        if self.shared.stop.load(Ordering::Relaxed) {
            control.stop();
            return Ok(());
        }
        let (width, height) = (frame.width(), frame.height());
        let mut buf = frame.buffer()?;
        let stride = buf.row_pitch();
        let data = buf.as_raw_buffer().to_vec();
        self.shared.publish(CapturedFrame { width, height, stride, data });
        Ok(())
    }

    fn on_closed(&mut self) -> Result<(), Self::Error> {
        self.shared.closed.store(true, Ordering::Relaxed);
        Ok(())
    }
}

pub fn start(target: &Target, shared: Arc<Shared>) -> Result<()> {
    let window = Window::from_raw_hwnd(target.id as usize as *mut std::ffi::c_void);
    let settings = Settings::new(
        window,
        // The real cursor stays visible above the click-through overlay.
        CursorCaptureSettings::WithoutCursor,
        // Windows 11 lets us hide the yellow capture border.
        DrawBorderSettings::WithoutBorder,
        SecondaryWindowSettings::Default,
        MinimumUpdateIntervalSettings::Default,
        DirtyRegionSettings::Default,
        ColorFormat::Bgra8,
        shared.clone(),
    );
    let control = Handler::start_free_threaded(settings).map_err(|e| anyhow!("could not start capture: {e}"))?;
    // Keep the capture running for the life of the process.
    std::mem::forget(control);
    Ok(())
}
