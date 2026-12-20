//! X11 / XWayland window capture for Linux.
//!
//! Proton and Wine games run as XWayland windows on Wayland desktops such as
//! KDE Plasma on CachyOS, so this covers them on both X11 and Wayland
//! sessions. A new frame is grabbed whenever the DAMAGE extension says the
//! window changed, using MIT-SHM when available.
// SPDX-License-Identifier: GPL-3.0-or-later

use super::{CapturedFrame, Shared, Target};
use anyhow::{anyhow, Context, Result};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use x11rb::connection::Connection;
use x11rb::protocol::damage::{self, ConnectionExt as _};
use x11rb::protocol::shm::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{self, AtomEnum, ConnectionExt as _, EventMask, ImageFormat, Window};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

fn atom(conn: &RustConnection, name: &str) -> Result<u32> {
    Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
}

fn window_title(conn: &RustConnection, win: Window) -> String {
    let utf8 = atom(conn, "UTF8_STRING").unwrap_or(0);
    let net_name = atom(conn, "_NET_WM_NAME").unwrap_or(0);
    if let Ok(Ok(r)) = conn.get_property(false, win, net_name, utf8, 0, 1024).map(|c| c.reply()) {
        if !r.value.is_empty() {
            return String::from_utf8_lossy(&r.value).into_owned();
        }
    }
    if let Ok(Ok(r)) = conn.get_property(false, win, AtomEnum::WM_NAME, AtomEnum::ANY, 0, 1024).map(|c| c.reply()) {
        return String::from_utf8_lossy(&r.value).into_owned();
    }
    String::new()
}

fn target_for(conn: &RustConnection, root: Window, win: Window) -> Result<Target> {
    let geo = conn.get_geometry(win)?.reply()?;
    let pos = conn.translate_coordinates(win, root, 0, 0)?.reply()?;
    Ok(Target {
        id: win as u64,
        title: window_title(conn, win),
        rect: (pos.dst_x as i32, pos.dst_y as i32, geo.width as u32, geo.height as u32),
    })
}

pub fn list_windows() -> Result<Vec<Target>> {
    let (conn, screen) = x11rb::connect(None).context("could not connect to the X server (XWayland)")?;
    let root = conn.setup().roots[screen].root;
    let list = atom(&conn, "_NET_CLIENT_LIST")?;
    let reply = conn.get_property(false, root, list, AtomEnum::WINDOW, 0, 4096)?.reply()?;
    let mut out = Vec::new();
    for win in reply.value32().into_iter().flatten() {
        if let Ok(t) = target_for(&conn, root, win) {
            if t.rect.2 > 1 && t.rect.3 > 1 && !t.title.is_empty() {
                out.push(t);
            }
        }
    }
    Ok(out)
}

pub fn window_info(id: u64) -> Result<Target> {
    let (conn, screen) = x11rb::connect(None).context("could not connect to the X server (XWayland)")?;
    let root = conn.setup().roots[screen].root;
    target_for(&conn, root, id as Window).context("that window is gone")
}

pub fn active_window() -> Result<Target> {
    let (conn, screen) = x11rb::connect(None).context("could not connect to the X server (XWayland)")?;
    let root = conn.setup().roots[screen].root;
    let active = atom(&conn, "_NET_ACTIVE_WINDOW")?;
    let reply = conn.get_property(false, root, active, AtomEnum::WINDOW, 0, 1)?.reply()?;
    let win = reply
        .value32()
        .and_then(|mut v| v.next())
        .filter(|w| *w != 0)
        .ok_or_else(|| anyhow!("no active X11 window. Native Wayland apps can't be captured yet; Proton and Wine games can"))?;
    target_for(&conn, root, win)
}

/// A System V shared memory segment attached to the X server.
struct ShmBuf {
    seg: shm::Seg,
    addr: *mut u8,
    size: usize,
}

impl ShmBuf {
    fn new(conn: &RustConnection, size: usize) -> Result<ShmBuf> {
        unsafe {
            let id = libc::shmget(libc::IPC_PRIVATE, size, libc::IPC_CREAT | 0o600);
            if id < 0 {
                return Err(anyhow!("shmget failed"));
            }
            let addr = libc::shmat(id, std::ptr::null(), 0);
            if addr as isize == -1 {
                libc::shmctl(id, libc::IPC_RMID, std::ptr::null_mut());
                return Err(anyhow!("shmat failed"));
            }
            let seg = conn.generate_id()?;
            let ok = conn.shm_attach(seg, id as u32, false).map(|c| c.check());
            // Mark for removal now; it stays alive while attached.
            libc::shmctl(id, libc::IPC_RMID, std::ptr::null_mut());
            match ok {
                Ok(Ok(())) => Ok(ShmBuf { seg, addr: addr as *mut u8, size }),
                _ => {
                    libc::shmdt(addr);
                    Err(anyhow!("the X server refused shared memory"))
                }
            }
        }
    }

    fn detach(&self, conn: &RustConnection) {
        let _ = conn.shm_detach(self.seg);
        unsafe {
            libc::shmdt(self.addr as *const libc::c_void);
        }
    }
}

// The shared memory pointer is only used by the capture thread.
unsafe impl Send for ShmBuf {}

struct Grabber {
    conn: RustConnection,
    win: Window,
    width: u32,
    height: u32,
    shm: Option<ShmBuf>,
    shm_ok: bool,
}

impl Grabber {
    fn resize(&mut self, w: u32, h: u32) {
        self.width = w;
        self.height = h;
        if let Some(s) = self.shm.take() {
            s.detach(&self.conn);
        }
        if self.shm_ok {
            match ShmBuf::new(&self.conn, (w * h * 4) as usize) {
                Ok(s) => self.shm = Some(s),
                Err(e) => {
                    log::warn!("MIT-SHM unavailable ({e}); using slower plain capture");
                    self.shm_ok = false;
                }
            }
        }
    }

    fn grab(&mut self) -> Result<CapturedFrame> {
        let (w, h) = (self.width, self.height);
        if let Some(s) = &self.shm {
            let r = self
                .conn
                .shm_get_image(self.win, 0, 0, w as u16, h as u16, !0, ImageFormat::Z_PIXMAP.into(), s.seg, 0)?
                .reply()?;
            if r.size as usize > s.size {
                return Err(anyhow!("unexpected image size"));
            }
            let data = unsafe { std::slice::from_raw_parts(s.addr, (w * h * 4) as usize) }.to_vec();
            return Ok(CapturedFrame { width: w, height: h, stride: w * 4, data });
        }
        let r = self.conn.get_image(ImageFormat::Z_PIXMAP, self.win, 0, 0, w as u16, h as u16, !0)?.reply()?;
        let stride = (r.data.len() as u32 / h.max(1)).max(w * 4);
        Ok(CapturedFrame { width: w, height: h, stride, data: r.data })
    }
}

/// Starts capturing `target` on a background thread.
pub fn start(target: &Target, shared: Arc<Shared>) -> Result<()> {
    let (conn, _screen) = x11rb::connect(None).context("could not connect to the X server (XWayland)")?;
    let win = target.id as Window;
    conn.damage_query_version(1, 1)?.reply().context("the X server has no DAMAGE extension")?;
    let shm_ok = conn.shm_query_version().map(|c| c.reply().is_ok()).unwrap_or(false);
    conn.change_window_attributes(win, &xproto::ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY))?;
    let damage_id = conn.generate_id()?;
    conn.damage_create(damage_id, win, damage::ReportLevel::NON_EMPTY)?.check()?;
    let geo = conn.get_geometry(win)?.reply()?;
    conn.flush()?;

    let mut g = Grabber { conn, win, width: 0, height: 0, shm: None, shm_ok };
    g.resize(geo.width as u32, geo.height as u32);

    std::thread::Builder::new().name("x11-capture".into()).spawn(move || {
        let mut dirty = true;
        loop {
            if shared.stop.load(Ordering::Relaxed) {
                break;
            }
            // Block for the next event, then drain whatever else is queued.
            let first = match g.conn.wait_for_event() {
                Ok(e) => e,
                Err(e) => {
                    shared.fail(format!("X connection lost: {e}"));
                    break;
                }
            };
            let mut ev = Some(first);
            while let Some(e) = ev {
                log::trace!("x11 event: {e:?}");
                match e {
                    Event::DamageNotify(_) => dirty = true,
                    Event::ConfigureNotify(c) if c.window == g.win => {
                        if c.width as u32 != g.width || c.height as u32 != g.height {
                            g.resize(c.width as u32, c.height as u32);
                            dirty = true;
                        }
                    }
                    Event::DestroyNotify(d) if d.window == g.win => {
                        shared.closed.store(true, Ordering::Relaxed);
                        return;
                    }
                    Event::UnmapNotify(_) => {}
                    _ => {}
                }
                ev = g.conn.poll_for_event().ok().flatten();
            }
            if dirty {
                let _ = g.conn.damage_subtract(damage_id, x11rb::NONE, x11rb::NONE);
                match g.grab() {
                    Ok(f) => shared.publish(f),
                    // Minimised or briefly unmapped windows can't be read; wait for the next change.
                    Err(e) => log::debug!("capture skipped: {e}"),
                }
                dirty = false;
                let _ = g.conn.flush();
            }
        }
    })?;
    Ok(())
}
