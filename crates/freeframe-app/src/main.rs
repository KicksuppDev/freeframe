//! FreeFrame settings app. Pick options, press Scale, then click your game.
// SPDX-License-Identifier: GPL-3.0-or-later
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod hotkey;
mod update;

use eframe::egui;
use std::sync::{Arc, Mutex};
use freeframe_core::{FlowQuality, FrameGenMode, ScalingMode, Settings};
use serde::Deserialize;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([440.0, 640.0]).with_min_inner_size([380.0, 480.0]).with_title("FreeFrame"),
        ..Default::default()
    };
    eframe::run_native("FreeFrame", options, Box::new(|cc| Ok(Box::new(App::new(cc.egui_ctx.clone())))))
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default)]
struct Status {
    state: String,
    message: String,
    target: String,
    gpu: String,
    capture_fps: f32,
    output_fps: f32,
    input: (u32, u32),
    output: (u32, u32),
    motion: String,
    per_capture: u32,
}

#[derive(Clone)]
struct WindowItem {
    id: u64,
    title: String,
}

struct App {
    settings: Settings,
    saved: Settings,
    child: Option<Child>,
    status: Status,
    last_poll: Instant,
    windows: Vec<WindowItem>,
    /// None = the focused window after the start delay.
    chosen: Option<u64>,
    error: Option<String>,
    update: Arc<Mutex<UpdateState>>,
    gpus: Vec<String>,
    hotkey: Option<std::sync::mpsc::Receiver<()>>,
}

#[derive(Clone)]
enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(update::Update),
    Installing,
    Installed(String),
    Failed(String),
}

fn overlay_path() -> PathBuf {
    let name = if cfg!(windows) { "freeframe-overlay.exe" } else { "freeframe-overlay" };
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(name))).unwrap_or_else(|| PathBuf::from(name))
}

fn command() -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(overlay_path());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

fn status_path() -> Option<PathBuf> {
    Settings::config_path().ok().map(|p| p.with_file_name("status.toml"))
}

impl App {
    fn new(ctx: egui::Context) -> App {
        let settings = Settings::load();
        let mut app = App {
            saved: settings.clone(),
            settings,
            child: None,
            status: Status::default(),
            last_poll: Instant::now(),
            windows: Vec::new(),
            chosen: None,
            error: None,
            update: Arc::new(Mutex::new(UpdateState::Idle)),
            gpus: Vec::new(),
            hotkey: None,
        };
        if app.settings.hotkey {
            app.hotkey = Some(hotkey::spawn(ctx));
        }
        if let Ok(out) = command().arg("--list-gpus").output() {
            app.gpus = String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).filter(|l| !l.is_empty()).collect();
        }
        app.refresh_windows();
        if app.settings.check_updates {
            app.check_updates();
        }
        app
    }

    fn refresh_windows(&mut self) {
        match command().arg("--list").output() {
            Ok(out) if out.status.success() => {
                self.windows = String::from_utf8_lossy(&out.stdout)
                    .lines()
                    .filter_map(|l| {
                        let (id, title) = l.split_once('\t')?;
                        Some(WindowItem { id: id.parse().ok()?, title: title.to_string() })
                    })
                    .filter(|w| w.title != "FreeFrame")
                    .collect();
            }
            Ok(out) => self.error = Some(String::from_utf8_lossy(&out.stderr).trim().to_string()),
            Err(e) => self.error = Some(format!("Couldn't run {}: {e}", overlay_path().display())),
        }
    }

    fn check_updates(&self) {
        let state = self.update.clone();
        *state.lock().unwrap() = UpdateState::Checking;
        std::thread::spawn(move || {
            let next = match update::check() {
                Ok(Some(u)) => UpdateState::Available(u),
                Ok(None) => UpdateState::UpToDate,
                Err(e) => UpdateState::Failed(format!("{e:#}")),
            };
            *state.lock().unwrap() = next;
        });
    }

    fn install_update(&mut self, u: update::Update) {
        self.stop();
        let state = self.update.clone();
        *state.lock().unwrap() = UpdateState::Installing;
        std::thread::spawn(move || {
            let next = match update::install(&u) {
                Ok(()) => UpdateState::Installed(u.version.clone()),
                Err(e) => UpdateState::Failed(format!("Update failed: {e:#}")),
            };
            *state.lock().unwrap() = next;
        });
    }

    fn updates_ui(&mut self, ui: &mut egui::Ui) {
        let state = self.update.lock().unwrap().clone();
        section(ui, |ui| {
            ui.strong("Updates");
            ui.horizontal(|ui| {
                ui.label(format!("Version {}", update::CURRENT));
                let busy = matches!(state, UpdateState::Checking | UpdateState::Installing);
                if ui.add_enabled(!busy, egui::Button::new("Check for updates")).clicked() {
                    self.check_updates();
                }
            });
            match &state {
                UpdateState::Idle => {}
                UpdateState::Checking => {
                    ui.label("Checking…");
                }
                UpdateState::UpToDate => {
                    ui.label("You have the latest version.");
                }
                UpdateState::Available(u) => {
                    ui.label(format!("Version {} is available.", u.version));
                    if !u.notes.trim().is_empty() {
                        ui.small(u.notes.lines().take(6).collect::<Vec<_>>().join("\n"));
                    }
                    if ui.button(format!("Update to {}", u.version)).clicked() {
                        self.install_update(u.clone());
                    }
                }
                UpdateState::Installing => {
                    ui.label("Downloading and installing…");
                }
                UpdateState::Installed(v) => {
                    ui.label(format!("Version {v} is installed."));
                    if ui.button("Restart FreeFrame").clicked() {
                        self.stop();
                        update::restart();
                    }
                }
                UpdateState::Failed(e) => {
                    ui.colored_label(egui::Color32::from_rgb(220, 150, 80), e);
                }
            }
            ui.checkbox(&mut self.settings.check_updates, "Check when FreeFrame opens");
        });
    }

    fn running(&mut self) -> bool {
        if let Some(c) = self.child.as_mut() {
            if let Ok(Some(_)) = c.try_wait() {
                self.child = None;
            }
        }
        self.child.is_some()
    }

    /// The hotkey: stop if running, otherwise start on the window that has
    /// focus right now (the game you pressed it in), with no delay.
    fn toggle_from_hotkey(&mut self) {
        if !self.settings.hotkey {
            return;
        }
        if self.running() {
            self.stop();
        } else {
            self.start_with(true);
        }
    }

    fn start(&mut self) {
        self.start_with(false);
    }

    fn start_with(&mut self, now: bool) {
        self.error = None;
        if let Err(e) = self.settings.save() {
            self.error = Some(format!("Couldn't save settings: {e}"));
            return;
        }
        self.saved = self.settings.clone();
        if let Some(p) = status_path() {
            let _ = std::fs::remove_file(p);
        }
        let mut c = command();
        if let Some(id) = self.chosen {
            c.arg("--window").arg(id.to_string());
        } else if now {
            c.arg("--delay").arg("0");
        }
        match c.spawn() {
            Ok(child) => self.child = Some(child),
            Err(e) => self.error = Some(format!("Couldn't start the overlay: {e}")),
        }
    }

    fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.status = Status::default();
    }

    fn poll_status(&mut self) {
        if self.last_poll.elapsed() < Duration::from_millis(500) {
            return;
        }
        self.last_poll = Instant::now();
        if let Some(text) = status_path().and_then(|p| std::fs::read_to_string(p).ok()) {
            if let Ok(s) = toml::from_str::<Status>(&text) {
                self.status = s;
            }
        }
    }
}

fn section(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(4.0);
}

impl Drop for App {
    fn drop(&mut self) {
        self.stop();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let pressed = self.hotkey.as_ref().map(|r| r.try_iter().count() > 0).unwrap_or(false);
        if pressed {
            self.toggle_from_hotkey();
        }
        self.poll_status();
        let running = self.running();
        ui.ctx().request_repaint_after(Duration::from_millis(500));

        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(6.0);
            ui.heading("FreeFrame");
            ui.label("Free, open source upscaling and frame generation for windowed games.");
            ui.add_space(8.0);

            ui.add_enabled_ui(!running, |ui| {
                section(ui, |ui| {
                    ui.strong("Game window");
                    let label = match self.chosen {
                        None => format!("The focused window, {} s after Scale", self.settings.start_delay_secs),
                        Some(id) => self.windows.iter().find(|w| w.id == id).map(|w| w.title.clone()).unwrap_or_else(|| "(gone)".into()),
                    };
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt("window").width(280.0).selected_text(label).show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.chosen, None, "The focused window after the delay");
                            for w in self.windows.clone() {
                                ui.selectable_value(&mut self.chosen, Some(w.id), w.title);
                            }
                        });
                        if ui.button("Refresh").clicked() {
                            self.refresh_windows();
                        }
                    });
                    if self.chosen.is_none() {
                        ui.add(egui::Slider::new(&mut self.settings.start_delay_secs, 1..=10).text("seconds to click your game"));
                    }
                    ui.small("Run the game in windowed or borderless windowed mode, at a lower resolution than your screen.");
                    ui.checkbox(&mut self.settings.hotkey, format!("{} in the game starts and stops scaling (while this app is open)", hotkey::LABEL));
                });

                section(ui, |ui| {
                    ui.strong("Upscaling");
                    egui::ComboBox::from_label("Method").selected_text(self.settings.scaling.label()).show_ui(ui, |ui| {
                        for m in ScalingMode::ALL {
                            ui.selectable_value(&mut self.settings.scaling, m, m.label());
                        }
                    });
                    if self.settings.scaling != ScalingMode::Off {
                        ui.checkbox(&mut self.settings.fit_to_screen, "Fill the screen (keeps the shape)");
                        if !self.settings.fit_to_screen {
                            ui.add(egui::Slider::new(&mut self.settings.scale_factor, 1.0..=4.0).step_by(0.25).text("× size"));
                        }
                    }
                    if self.settings.scaling != ScalingMode::Off && cfg!(target_os = "linux") {
                        ui.checkbox(&mut self.settings.scale_cursor, "Line up the mouse with the upscaled picture");
                    }
                    if matches!(self.settings.scaling, ScalingMode::Fsr1 | ScalingMode::Bilinear | ScalingMode::Nis) {
                        ui.add(egui::Slider::new(&mut self.settings.sharpness, 0.0..=1.0).text("Sharpness"));
                    }
                    if self.settings.scaling == ScalingMode::Nis {
                        ui.small("NIS upscales up to 2x; for bigger jumps FreeFrame uses FSR 1.");
                    }
                });

                section(ui, |ui| {
                    ui.strong("Frame generation");
                    ui.horizontal(|ui| {
                        for m in FrameGenMode::ALL {
                            ui.selectable_value(&mut self.settings.frame_gen, m, m.label());
                        }
                    });
                    if self.settings.frame_gen == FrameGenMode::Auto {
                        ui.small("Auto shows as many frames per game frame (up to 4x) as your screen's refresh rate allows.");
                    }
                    if self.settings.frame_gen != FrameGenMode::Off {
                        egui::ComboBox::from_label("Motion quality").selected_text(self.settings.flow_quality.label()).show_ui(ui, |ui| {
                            for q in FlowQuality::ALL {
                                ui.selectable_value(&mut self.settings.flow_quality, q, q.label());
                            }
                        });
                        ui.checkbox(&mut self.settings.keep_hud_sharp, "Keep the HUD and other still parts sharp");
                        ui.checkbox(&mut self.settings.hardware_flow, "Use the NVIDIA optical flow engine (RTX 30 or newer, experimental)");
                        ui.small("Works best when the game runs at a steady frame rate (cap it in the game or with MangoHud). Adds about one game frame of delay.");
                    }
                });

                section(ui, |ui| {
                    ui.strong("Display");
                    ui.checkbox(&mut self.settings.confine_cursor, "Keep the mouse inside the game window while it's focused");
                    let auto = "Automatic (NVIDIA first)".to_string();
                    let shown = if self.settings.gpu.is_empty() { auto.clone() } else { self.settings.gpu.clone() };
                    egui::ComboBox::from_label("Graphics card").selected_text(shown).show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.settings.gpu, String::new(), auto);
                        for g in self.gpus.clone() {
                            ui.selectable_value(&mut self.settings.gpu, g.clone(), g);
                        }
                    });
                    ui.checkbox(&mut self.settings.vsync, "Sync to the screen's refresh (less tearing)");
                    ui.checkbox(&mut self.settings.show_fps, "Show frame rates here");
                    ui.checkbox(&mut self.settings.debug_flow, "Show the motion field (for testing)");
                });
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if running {
                    if ui.add_sized([120.0, 32.0], egui::Button::new("Stop")).clicked() {
                        self.stop();
                    }
                } else if ui.add_sized([120.0, 32.0], egui::Button::new("Scale")).clicked() {
                    self.start();
                }
                if self.settings != self.saved && !running && ui.button("Save settings").clicked() {
                    match self.settings.save() {
                        Ok(()) => self.saved = self.settings.clone(),
                        Err(e) => self.error = Some(format!("Couldn't save settings: {e}")),
                    }
                }
            });

            ui.add_space(6.0);
            if let Some(e) = &self.error {
                ui.colored_label(egui::Color32::from_rgb(220, 80, 80), e);
            }
            let s = &self.status;
            match s.state.as_str() {
                "waiting" => {
                    ui.label(&s.message);
                }
                "running" if running => {
                    ui.label(format!("Scaling \"{}\" on {}", s.target, s.gpu));
                    ui.label(format!("{}×{} upscaled to {}×{}", s.input.0, s.input.1, s.output.0, s.output.1));
                    if self.settings.show_fps {
                        ui.label(format!("Game: {:.0} fps, shown: {:.0} fps", s.capture_fps, s.output_fps));
                    }
                    if !s.motion.is_empty() {
                        ui.label(format!("Motion estimated by: {}", s.motion));
                    }
                    if self.settings.frame_gen == FrameGenMode::Auto && s.per_capture > 0 {
                        ui.label(format!("Auto frame generation: {}x right now", s.per_capture));
                    }
                }
                "error" => {
                    ui.colored_label(egui::Color32::from_rgb(220, 80, 80), &s.message);
                }
                "stopped" if !running => {
                    ui.label(&s.message);
                }
                _ => {}
            }
            ui.add_space(10.0);
            self.updates_ui(ui);
        });
    }
}
