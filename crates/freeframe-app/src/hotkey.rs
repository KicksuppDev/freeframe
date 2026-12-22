//! The global Ctrl+Alt+S hotkey that starts and stops scaling while the app
//! is open, so you never have to leave the game.
//!
//! On Linux it is grabbed on the X server (XWayland on Wayland desktops), so
//! it works while an X11 or XWayland game (including Proton games) has focus.
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::mpsc::{channel, Receiver};

pub const LABEL: &str = "Ctrl+Alt+S";

/// Starts listening on a background thread. Each press arrives on the
/// receiver and asks `ctx` to repaint, so the app reacts even when it isn't
/// focused.
pub fn spawn(ctx: eframe::egui::Context) -> Receiver<()> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name("hotkey".into())
        .spawn(move || {
            let notify = move || {
                let ok = tx.send(()).is_ok();
                ctx.request_repaint();
                ok
            };
            if let Err(e) = listen(notify) {
                eprintln!("FreeFrame: the {LABEL} hotkey is unavailable: {e:#}");
            }
        })
        .ok();
    rx
}

#[cfg(target_os = "linux")]
fn listen(mut notify: impl FnMut() -> bool) -> anyhow::Result<()> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, GrabMode, ModMask};
    use x11rb::protocol::Event;

    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots[screen].root;
    let (min, max) = (conn.setup().min_keycode, conn.setup().max_keycode);
    let map = conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
    let per = map.keysyms_per_keycode.max(1) as usize;
    const XK_S: u32 = 0x73;
    const XK_CAPITAL_S: u32 = 0x53;
    let keycode = map
        .keysyms
        .chunks(per)
        .position(|k| k.first().is_some_and(|&s| s == XK_S || s == XK_CAPITAL_S))
        .map(|i| min + i as u8)
        .ok_or_else(|| anyhow::anyhow!("no S key in the keyboard map"))?;
    let base = ModMask::CONTROL | ModMask::M1;
    // Also grab with Caps Lock and Num Lock on, which X counts as modifiers.
    for extra in [ModMask::from(0u16), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2] {
        conn.grab_key(false, root, base | extra, keycode, GrabMode::ASYNC, GrabMode::ASYNC)?
            .check()
            .map_err(|e| anyhow::anyhow!("another program already uses {LABEL} ({e:?})"))?;
    }
    conn.flush()?;
    let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
    loop {
        if let Event::KeyPress(_) = conn.wait_for_event()? {
            // Holding the keys repeats the press; act once.
            if last.elapsed() > std::time::Duration::from_millis(400) && !notify() {
                return Ok(());
            }
            last = std::time::Instant::now();
        }
    }
}

#[cfg(windows)]
fn listen(mut notify: impl FnMut() -> bool) -> anyhow::Result<()> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};
    unsafe {
        if RegisterHotKey(std::ptr::null_mut(), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'S' as u32) == 0 {
            anyhow::bail!("another program already uses {LABEL}");
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            if msg.message == WM_HOTKEY && !notify() {
                break;
            }
        }
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn listen(_notify: impl FnMut() -> bool) -> anyhow::Result<()> {
    anyhow::bail!("not supported on this system")
}
