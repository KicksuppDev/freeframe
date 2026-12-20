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
