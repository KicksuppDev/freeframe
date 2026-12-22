//! FreeFrame overlay: captures one game window and shows it upscaled, with
//! generated frames, in a borderless click-through window on the same screen.
//!
//! The settings app starts and stops this process. It can also be run by
//! hand: `freeframe-overlay --active` grabs whatever window is focused after
//! the start delay.
// SPDX-License-Identifier: GPL-3.0-or-later

mod capture;
mod cursor;
mod present;
mod status;

use anyhow::{Context, Result};
use capture::{CapturedFrame, Shared, Target};
use clap::Parser;
use freeframe_core::{Gpu, Processor, Settings};
use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowAttributes, WindowId, WindowLevel};

#[derive(Parser)]
#[command(version, about)]
struct Args {
    /// Print the windows that can be captured (id, tab, title) and exit.
    #[arg(long)]
    list: bool,
    /// Print the graphics cards that can be used, one per line, and exit.
    #[arg(long)]
    list_gpus: bool,
    /// Capture this window (X11 window id or Windows HWND, decimal).
    #[arg(long)]
    window: Option<u64>,
    /// Seconds to wait before grabbing the focused window (default: from settings).
    #[arg(long)]
    delay: Option<u32>,
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let args = Args::parse();
    if args.list_gpus {
        for name in freeframe_core::list_gpus() {
            println!("{name}");
        }
        return Ok(());
    }
    if args.list {
        for t in capture::list_windows()? {
            println!("{}\t{}", t.id, t.title.replace(['\t', '\n'], " "));
        }
        return Ok(());
    }
    let settings = Settings::load();
    let result = run(args, settings);
    if let Err(e) = &result {
        status::write_error(&format!("{e:#}"));
    }
    result
}

fn run(args: Args, settings: Settings) -> Result<()> {
    let target = match args.window {
        Some(id) => capture::window_info(id)?,
        None => {
            let delay = args.delay.unwrap_or(settings.start_delay_secs);
            status::write_waiting(delay);
            std::thread::sleep(Duration::from_secs(delay as u64));
            capture::active_window()?
        }
    };
    log::info!("capturing \"{}\" at {:?}", target.title, target.rect);

    let shared = Shared::new();
    capture::start(&target, shared.clone())?;

    #[cfg(target_os = "linux")]
    let event_loop = {
        // Use X11 (XWayland on Wayland desktops): it lets the overlay stay
        // above the game and pass clicks through to it.
        use winit::platform::x11::EventLoopBuilderExtX11;
        EventLoop::builder().with_x11().build()?
    };
    #[cfg(not(target_os = "linux"))]
    let event_loop = EventLoop::new()?;

    event_loop.set_control_flow(ControlFlow::Poll);
    let mut app = App::new(settings, target, shared);
    event_loop.run_app(&mut app)?;
    if let Some(e) = app.fatal.take() {
        return Err(e);
    }
    status::write_stopped();
    Ok(())
}

struct Scheduled {
    /// Index into the processor's frames for this capture.
    index: u32,
    count: u32,
    at: Instant,
}

struct Gfx {
    window: Arc<Window>,
    gpu: Gpu,
    presenter: present::Presenter,
    processor: Option<Processor>,
    /// Desktop position and size of the overlay window.
    origin: (i32, i32),
    size: (u32, u32),
    /// Where the picture is drawn in the overlay.
    picture: (f32, f32, f32, f32),
    cursor: Option<cursor::Mapper>,
    window_id: u64,
    _confiner: Option<cursor::Confiner>,
}

struct App {
    settings: Settings,
    target: Target,
    shared: Arc<Shared>,
    gfx: Option<Gfx>,
    fatal: Option<anyhow::Error>,
    queue: VecDeque<Scheduled>,
    last_capture: Option<Instant>,
    /// Smoothed time between captured frames.
    interval: Duration,
    /// The screen's refresh rate, for the automatic frame generation mode.
    refresh_hz: f32,
    stats: status::Stats,
}

impl App {
    fn new(settings: Settings, target: Target, shared: Arc<Shared>) -> App {
        App {
            settings,
            target,
            shared,
            gfx: None,
            fatal: None,
            queue: VecDeque::new(),
            last_capture: None,
            interval: Duration::from_millis(33),
            refresh_hz: 60.0,
            stats: status::Stats::default(),
        }
    }

    fn create(&mut self, el: &ActiveEventLoop) -> Result<()> {
        // Cover the monitor the game is on.
        let (tx, ty, tw, th) = self.target.rect;
        let center = (tx + tw as i32 / 2, ty + th as i32 / 2);
        let monitor = el
            .available_monitors()
            .find(|m| {
                let p = m.position();
                let s = m.size();
                center.0 >= p.x && center.1 >= p.y && center.0 < p.x + s.width as i32 && center.1 < p.y + s.height as i32
            })
            .or_else(|| el.primary_monitor())
            .or_else(|| el.available_monitors().next())
            .context("no monitor found")?;
        let (mpos, msize) = (monitor.position(), monitor.size());
        if let Some(mhz) = monitor.refresh_rate_millihertz() {
            self.refresh_hz = (mhz as f32 / 1000.0).clamp(24.0, 1000.0);
        }
        log::info!("screen refresh rate: {:.1} Hz", self.refresh_hz);

        let mut attrs = WindowAttributes::default()
            .with_title("FreeFrame")
            .with_decorations(false)
            .with_resizable(false)
            .with_active(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_position(PhysicalPosition::new(mpos.x, mpos.y))
            .with_inner_size(PhysicalSize::new(msize.width, msize.height));
        #[cfg(target_os = "linux")]
        {
            // Unmanaged window: the window manager won't move it or put the
            // game above it when the game gets focus.
            use winit::platform::x11::WindowAttributesExtX11;
            attrs = attrs.with_override_redirect(true);
        }
        #[cfg(not(target_os = "linux"))]
        {
            attrs = attrs.with_fullscreen(Some(winit::window::Fullscreen::Borderless(Some(monitor.clone()))));
        }
        let window = Arc::new(el.create_window(attrs)?);
        if let Err(e) = window.set_cursor_hittest(false) {
            log::warn!("could not make the overlay click-through: {e}");
        }

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone())?;
        let adapter = freeframe_core::pick_adapter(&instance, Some(&surface), &self.settings.gpu, self.settings.hardware_flow)?;
        let gpu = Gpu::from_adapter(instance, adapter)?;
        log::info!("GPU: {}", gpu.adapter_name());
        self.stats.gpu = gpu.adapter_name();
        self.stats.target = self.target.title.clone();
        let size = window.inner_size();
        let presenter = present::Presenter::new(&gpu, surface, (size.width.max(1), size.height.max(1)), self.settings.vsync)?;
        let window_id = native_window_id(&window);
        let confiner = if self.settings.confine_cursor {
            cursor::Confiner::start(self.target.id).map_err(|e| log::warn!("can't keep the mouse in the game window: {e:#}")).ok()
        } else {
            None
        };
        self.gfx = Some(Gfx {
            window,
            gpu,
            presenter,
            processor: None,
            origin: (mpos.x, mpos.y),
            size: (msize.width, msize.height),
            picture: (0.0, 0.0, 0.0, 0.0),
            cursor: None,
            window_id,
            _confiner: confiner,
        });
        Ok(())
    }

    fn on_frame(&mut self, frame: CapturedFrame) {
        let now = Instant::now();
        if let Some(prev) = self.last_capture {
            let dt = now - prev;
            // Ignore long pauses (menus, loading) when smoothing.
            if dt < Duration::from_millis(200) {
                self.interval = self.interval.mul_f32(0.9) + dt.mul_f32(0.1);
            }
        }
        self.last_capture = Some(now);
        self.stats.count_capture(now);

        let Some(gfx) = self.gfx.as_mut() else { return };
        let in_size = (frame.width, frame.height);
        let screen = gfx.presenter.size();
        let out_size = self.settings.output_size(in_size, screen);
        let out_size = (out_size.0.min(screen.0), out_size.1.min(screen.1));
        let rebuild = gfx.processor.as_ref().map(|p| p.in_size != in_size || p.out_size != out_size).unwrap_or(true);
        if rebuild {
            log::info!("{}x{} -> {}x{}", in_size.0, in_size.1, out_size.0, out_size.1);
            gfx.processor = Some(Processor::new(&gfx.gpu, &self.settings, in_size, out_size, wgpu::TextureFormat::Bgra8Unorm));
            self.queue.clear();
            self.stats.input = in_size;
            self.stats.output = out_size;
            let hw = gfx.processor.as_ref().map(|p| p.uses_hardware_flow()).unwrap_or(false);
            self.stats.motion = if self.settings.frame_gen == freeframe_core::FrameGenMode::Off {
                String::new()
            } else if hw {
                "NVIDIA optical flow engine".into()
            } else {
                "shaders".into()
            };

            let scaled = out_size != in_size;
            // Without upscaling, put the picture exactly over the game window,
            // so the real cursor and clicks already line up.
            let anchor = if scaled {
                None
            } else {
                let rect = capture::window_info(self.target.id).map(|t| t.rect).unwrap_or(self.target.rect);
                Some(((rect.0 - gfx.origin.0) as f32, (rect.1 - gfx.origin.1) as f32))
            };
            gfx.picture = gfx.presenter.picture_rect(out_size, anchor);
            if scaled && self.settings.scale_cursor {
                if gfx.cursor.is_none() {
                    match cursor::Mapper::new(self.target.id, gfx.window_id) {
                        Ok(m) => gfx.cursor = Some(m),
                        Err(e) => log::warn!("cursor scaling unavailable: {e:#}"),
                    }
                }
                if let Some(m) = gfx.cursor.as_mut() {
                    m.set_layout(cursor::Layout { overlay_origin: gfx.origin, overlay_size: gfx.size, picture: gfx.picture, game_size: in_size });
                }
            } else if gfx.cursor.take().is_some() {
                // Back to plain click-through everywhere; the real cursor reappears.
                let _ = gfx.window.set_cursor_hittest(false);
            }
        }
        let processor = gfx.processor.as_mut().unwrap();
        if self.settings.frame_gen == freeframe_core::FrameGenMode::Auto {
            // As many frames per game frame as the screen can show. The gaps
            // between the thresholds stop it flipping on small fps changes.
            let ideal = self.refresh_hz * self.interval.as_secs_f32();
            let cur = processor.per_capture();
            let next = auto_per_capture(cur, ideal).min(processor.max_per_capture());
            if next != cur {
                log::info!("auto frame generation: {}x ({:.0} fps game, {:.0} Hz screen)", next.min(processor.max_per_capture()), 1.0 / self.interval.as_secs_f32(), self.refresh_hz);
            }
            processor.set_per_capture(next);
        }
        self.stats.per_capture = processor.per_capture();
        self.stats.scene_cuts = processor.scene_cuts;
        // Frames still waiting from the previous capture would be overwritten; drop them.
        self.queue.clear();
        processor.upload(&gfx.gpu.queue, &frame.data, frame.stride);
        let mut enc = gfx.gpu.device.create_command_encoder(&Default::default());
        let count = processor.process(&gfx.gpu, &mut enc);
        gfx.gpu.queue.submit(Some(enc.finish()));
        // Spread the frames evenly over one capture interval.
        let step = self.interval / count;
        for i in 0..count {
            self.queue.push_back(Scheduled { index: i, count, at: now + step * i });
        }
    }

    fn present_due(&mut self) {
        let Some(gfx) = self.gfx.as_mut() else { return };
        let Some(processor) = gfx.processor.as_ref() else { return };
        while let Some(s) = self.queue.front() {
            if s.at > Instant::now() {
                break;
            }
            let s = self.queue.pop_front().unwrap();
            let view = processor.frame(s.index, s.count);
            let cursor = gfx.cursor.as_mut().and_then(|m| m.poll());
            if let Some(c) = &cursor {
                if let Some((w, h, rgba)) = &c.new_image {
                    gfx.presenter.set_cursor_image(&gfx.gpu, *w, *h, rgba);
                }
            }
            match gfx.presenter.present(&gfx.gpu, view, gfx.picture, cursor.map(|c| c.rect)) {
                Ok(()) => self.stats.count_output(Instant::now()),
                Err(e) => log::warn!("present failed: {e}"),
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_none() {
            if let Err(e) = self.create(el) {
                self.fatal = Some(e);
                el.exit();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => {
                if let Some(g) = self.gfx.as_mut() {
                    g.presenter.resize(&g.gpu, (size.width.max(1), size.height.max(1)));
                    g.processor = None;
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if self.shared.closed.load(Ordering::Relaxed) {
            if let Some(e) = self.shared.error.lock().unwrap().take() {
                self.fatal = Some(anyhow::anyhow!(e));
            }
            el.exit();
            return;
        }
        if let Some(frame) = self.shared.take() {
            self.on_frame(frame);
        }
        self.present_due();
        self.stats.maybe_write(&self.settings);
        // Sleep until the next scheduled frame, but keep checking for captures.
        let wait = self
            .queue
            .front()
            .map(|s| s.at.saturating_duration_since(Instant::now()))
            .unwrap_or(Duration::from_millis(1))
            .min(Duration::from_millis(1));
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
        if let Some(g) = &self.gfx {
            let _ = &g.window;
        }
    }
}

/// Frames per game frame for the automatic mode. `ideal` is the screen's
/// refresh rate divided by the game's frame rate. Never goes above it (that
/// would make frames wait for the screen), and the gaps between the
/// thresholds stop it flipping back and forth on small fps changes.
fn auto_per_capture(cur: u32, ideal: f32) -> u32 {
    let fit = (ideal + 0.1).floor().max(1.0) as u32;
    if ideal >= cur as f32 + 0.9 || ideal < cur as f32 - 0.15 {
        fit
    } else {
        cur
    }
}

#[cfg(test)]
mod tests {
    use super::auto_per_capture as a;

    #[test]
    fn auto_mode_fits_the_refresh_rate() {
        assert_eq!(a(4, 144.0 / 60.0), 2, "60 fps on 144 Hz");
        assert_eq!(a(4, 165.0 / 40.0), 4, "40 fps on 165 Hz");
        assert_eq!(a(4, 60.0 / 90.0), 1, "game faster than the screen");
        assert_eq!(a(2, 1.95), 2, "small dips keep the current mode");
        assert_eq!(a(2, 2.8), 2);
        assert_eq!(a(2, 2.95), 3);
        assert_eq!(a(3, 2.9), 3);
        assert_eq!(a(3, 2.8), 2, "too many frames for the screen");
    }
}

/// The platform's id for the overlay window (X11 window id or HWND).
fn native_window_id(window: &Window) -> u64 {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Xlib(h)) => h.window as u64,
        Ok(RawWindowHandle::Xcb(h)) => h.window.get() as u64,
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get() as u64,
        _ => 0,
    }
}
