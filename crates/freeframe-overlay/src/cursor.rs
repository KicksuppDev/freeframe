//! Keeps the mouse lined up with the upscaled picture.
//!
//! Clicks pass through the overlay to the real game window, which keeps its
//! own (smaller) size and position. Like Lossless Scaling, we therefore:
//! - hide the real cursor and draw the game's cursor on the overlay, at the
//!   spot of the upscaled picture that matches where the real cursor is over
//!   the game window, scaled up to match;
//! - only let clicks through where the game window is, so a click with the
//!   real cursor outside the game window can't reach the desktop or another
//!   window by accident.
//!
//! Linux (X11 / XWayland) only for now; on other systems this does nothing.
// SPDX-License-Identifier: GPL-3.0-or-later

/// Where and what to draw, in overlay window pixels.
pub struct CursorDraw {
    pub rect: (f32, f32, f32, f32),
    /// RGBA8, premultiplied alpha. Only set when the cursor image changed.
    pub new_image: Option<(u32, u32, Vec<u8>)>,
}

/// The overlay's layout: where the picture is drawn, in overlay pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layout {
    /// Top-left of the overlay window on the desktop.
    pub overlay_origin: (i32, i32),
    pub overlay_size: (u32, u32),
    /// The picture's rectangle inside the overlay window.
    pub picture: (f32, f32, f32, f32),
    /// Size of the captured game frames.
    pub game_size: (u32, u32),
}

#[cfg(target_os = "linux")]
pub use linux::Mapper;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Keeps the real mouse pointer inside the game window while the game has
/// focus, so it can't wander onto other monitors (like Lossless Scaling's
/// "clip cursor"). Released as soon as another window is focused, and when
/// this is dropped.
pub struct Confiner {
    stop: Arc<AtomicBool>,
}

impl Drop for Confiner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Confiner {
    pub fn start(game: u64) -> anyhow::Result<Confiner> {
        let stop = Arc::new(AtomicBool::new(false));
        platform_confine(game, stop.clone())?;
        Ok(Confiner { stop })
    }
}

/// Clamps a point into a rectangle (x, y, w, h). Returns None if it's inside.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn clamp_into(p: (i32, i32), r: (i32, i32, u32, u32)) -> Option<(i32, i32)> {
    let (x0, y0) = (r.0, r.1);
    let (x1, y1) = (r.0 + r.2 as i32 - 1, r.1 + r.3 as i32 - 1);
    if x1 < x0 || y1 < y0 {
        return None;
    }
    let c = (p.0.clamp(x0, x1), p.1.clamp(y0, y1));
    (c != p).then_some(c)
}

#[cfg(target_os = "linux")]
fn platform_confine(game: u64, stop: Arc<AtomicBool>) -> anyhow::Result<()> {
    use anyhow::Context;
    use std::time::{Duration, Instant};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};

    let (conn, screen) = x11rb::connect(None).context("no X server")?;
    let root = conn.setup().roots[screen].root;
    let active_atom = conn.intern_atom(false, b"_NET_ACTIVE_WINDOW")?.reply()?.atom;
    let game = game as u32;
    std::thread::Builder::new().name("confine-cursor".into()).spawn(move || {
        let mut rect: Option<(i32, i32, u32, u32)> = None;
        let mut checked = Instant::now() - Duration::from_secs(10);
        let mut focused = false;
        let mut focus_checked = Instant::now() - Duration::from_secs(10);
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(4));
            if focus_checked.elapsed() >= Duration::from_millis(100) {
                focus_checked = Instant::now();
                focused = conn
                    .get_property(false, root, active_atom, AtomEnum::WINDOW, 0, 1)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .and_then(|r| r.value32().and_then(|mut v| v.next()))
                    .map(|w| w == game)
                    .unwrap_or(false);
            }
            if !focused {
                continue;
            }
            if checked.elapsed() >= Duration::from_millis(250) || rect.is_none() {
                checked = Instant::now();
                let geo = conn.get_geometry(game).ok().and_then(|c| c.reply().ok());
                let pos = conn.translate_coordinates(game, root, 0, 0).ok().and_then(|c| c.reply().ok());
                match (geo, pos) {
                    (Some(g), Some(p)) => rect = Some((p.dst_x as i32, p.dst_y as i32, g.width as u32, g.height as u32)),
                    _ => return, // the game window is gone
                }
            }
            let Some(r) = rect else { continue };
            let Some(q) = conn.query_pointer(root).ok().and_then(|c| c.reply().ok()) else { continue };
            if let Some((x, y)) = clamp_into((q.root_x as i32, q.root_y as i32), r) {
                let _ = conn.warp_pointer(x11rb::NONE, root, 0, 0, 0, 0, x as i16, y as i16);
                let _ = conn.flush();
            }
        }
    })?;
    Ok(())
}

#[cfg(windows)]
fn platform_confine(game: u64, stop: Arc<AtomicBool>) -> anyhow::Result<()> {
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{ClipCursor, GetClientRect, GetForegroundWindow, IsWindow};
    let game = game as usize;
    std::thread::Builder::new().name("confine-cursor".into()).spawn(move || unsafe {
        let hwnd = game as HWND;
        let mut clipped = false;
        while !stop.load(Ordering::Relaxed) && IsWindow(hwnd) != 0 {
            if GetForegroundWindow() == hwnd {
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                let mut tl = POINT { x: rc.left, y: rc.top };
                let mut br = POINT { x: rc.right, y: rc.bottom };
                ClientToScreen(hwnd, &mut tl);
                ClientToScreen(hwnd, &mut br);
                let screen = RECT { left: tl.x, top: tl.y, right: br.x, bottom: br.y };
                ClipCursor(&screen);
                clipped = true;
            } else if clipped {
                ClipCursor(std::ptr::null());
                clipped = false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        ClipCursor(std::ptr::null());
    })?;
    Ok(())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn platform_confine(_game: u64, _stop: Arc<AtomicBool>) -> anyhow::Result<()> {
    anyhow::bail!("keeping the cursor in the game window isn't available on this system yet")
}

#[cfg(not(target_os = "linux"))]
pub struct Mapper;

#[cfg(not(target_os = "linux"))]
impl Mapper {
    pub fn new(_game: u64, _overlay: u64) -> anyhow::Result<Mapper> {
        anyhow::bail!("cursor scaling isn't available on this system yet")
    }
    pub fn set_layout(&mut self, _l: Layout) {}
    pub fn poll(&mut self) -> Option<CursorDraw> {
        None
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use super::{CursorDraw, Layout};
    use anyhow::{Context, Result};
    use std::time::{Duration, Instant};
    use x11rb::connection::Connection;
    use x11rb::protocol::shape::{self, ConnectionExt as _};
    use x11rb::protocol::xfixes::ConnectionExt as _;
    use x11rb::protocol::xproto::{ClipOrdering, ConnectionExt as _, Rectangle, Window};
    use x11rb::rust_connection::RustConnection;

    pub struct Mapper {
        conn: RustConnection,
        root: Window,
        game: Window,
        overlay: Window,
        layout: Option<Layout>,
        game_origin: (i32, i32),
        origin_checked: Instant,
        shaped_for: Option<(Layout, (i32, i32))>,
        serial: u32,
        image: (u32, u32, u32, u32), // width, height, xhot, yhot
    }

    impl Mapper {
        pub fn new(game: u64, overlay: u64) -> Result<Mapper> {
            let (conn, screen) = x11rb::connect(None).context("no X server")?;
            let root = conn.setup().roots[screen].root;
            conn.xfixes_query_version(4, 0)?.reply().context("the X server has no XFIXES extension")?;
            conn.shape_query_version()?.reply().context("the X server has no SHAPE extension")?;
            // Hidden for as long as this connection lives; X shows it again
            // automatically if the overlay exits or crashes.
            conn.xfixes_hide_cursor(root)?.check()?;
            conn.flush()?;
            let mut m = Mapper {
                conn,
                root,
                game: game as Window,
                overlay: overlay as Window,
                layout: None,
                game_origin: (0, 0),
                origin_checked: Instant::now() - Duration::from_secs(10),
                shaped_for: None,
                serial: 0,
                image: (0, 0, 0, 0),
            };
            m.refresh_origin();
            Ok(m)
        }

        pub fn set_layout(&mut self, l: Layout) {
            self.layout = Some(l);
            self.update_shape();
        }

        fn refresh_origin(&mut self) {
            if self.origin_checked.elapsed() < Duration::from_millis(250) {
                return;
            }
            self.origin_checked = Instant::now();
            if let Ok(Ok(r)) = self.conn.translate_coordinates(self.game, self.root, 0, 0).map(|c| c.reply()) {
                self.game_origin = (r.dst_x as i32, r.dst_y as i32);
            }
            self.update_shape();
        }

        /// Clicks go through only over the game window; elsewhere the overlay
        /// takes them (and ignores them).
        fn update_shape(&mut self) {
            let Some(l) = self.layout else { return };
            if self.shaped_for == Some((l, self.game_origin)) {
                return;
            }
            let (ow, oh) = (l.overlay_size.0 as i32, l.overlay_size.1 as i32);
            let gx = (self.game_origin.0 - l.overlay_origin.0).clamp(0, ow);
            let gy = (self.game_origin.1 - l.overlay_origin.1).clamp(0, oh);
            let gr = (gx + l.game_size.0 as i32).clamp(0, ow);
            let gb = (gy + l.game_size.1 as i32).clamp(0, oh);
            let rect = |x: i32, y: i32, w: i32, h: i32| Rectangle { x: x as i16, y: y as i16, width: w.max(0) as u16, height: h.max(0) as u16 };
            let rects = [
                rect(0, 0, ow, gy),        // above the game
                rect(0, gb, ow, oh - gb),  // below
                rect(0, gy, gx, gb - gy),  // left
                rect(gr, gy, ow - gr, gb - gy), // right
            ];
            let rects: Vec<_> = rects.into_iter().filter(|r| r.width > 0 && r.height > 0).collect();
            let _ = self.conn.shape_rectangles(shape::SO::SET, shape::SK::INPUT, ClipOrdering::UNSORTED, self.overlay, 0, 0, &rects);
            let _ = self.conn.flush();
            self.shaped_for = Some((l, self.game_origin));
        }

        pub fn poll(&mut self) -> Option<CursorDraw> {
            let l = self.layout?;
            self.refresh_origin();
            let c = self.conn.xfixes_get_cursor_image().ok()?.reply().ok()?;
            let mut new_image = None;
            if c.cursor_serial != self.serial || self.image.0 == 0 {
                self.serial = c.cursor_serial;
                self.image = (c.width as u32, c.height as u32, c.xhot as u32, c.yhot as u32);
                let mut rgba = Vec::with_capacity(c.cursor_image.len() * 4);
                for p in &c.cursor_image {
                    // XFixes gives premultiplied ARGB in 32-bit words.
                    rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]);
                }
                new_image = Some((c.width as u32, c.height as u32, rgba));
            }
            // Map the real pointer from the game window onto the picture.
            let (gw, gh) = (l.game_size.0.max(1) as f32, l.game_size.1.max(1) as f32);
            let u = ((c.x as i32 - self.game_origin.0) as f32 / gw).clamp(0.0, 1.0);
            let v = ((c.y as i32 - self.game_origin.1) as f32 / gh).clamp(0.0, 1.0);
            let (px, py, pw, ph) = l.picture;
            let scale = pw / gw;
            let (w, h, hx, hy) = self.image;
            let x = px + u * pw - hx as f32 * scale;
            let y = py + v * ph - hy as f32 * scale;
            Some(CursorDraw { rect: (x, y, w as f32 * scale, h as f32 * scale), new_image })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::clamp_into;

    #[test]
    fn clamps_points_into_the_game_window() {
        let r = (100, 50, 1920, 1080);
        assert_eq!(clamp_into((500, 500), r), None);
        assert_eq!(clamp_into((50, 500), r), Some((100, 500)));
        assert_eq!(clamp_into((3000, 2000), r), Some((2019, 1129)));
        assert_eq!(clamp_into((100, 49), r), Some((100, 50)));
    }
}
