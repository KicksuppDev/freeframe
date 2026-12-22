//! A small status file the settings app reads to show what the overlay is doing.
// SPDX-License-Identifier: GPL-3.0-or-later

use freeframe_core::Settings;
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Status {
    pub state: String,
    pub message: String,
    pub target: String,
    pub gpu: String,
    pub capture_fps: f32,
    pub output_fps: f32,
    pub input: (u32, u32),
    pub output: (u32, u32),
    pub motion: String,
    /// Frames shown per game frame (1 = no frame generation right now).
    pub per_capture: u32,
    pub scene_cuts: u64,
}

pub fn path() -> Option<std::path::PathBuf> {
    Settings::config_path().ok().map(|p| p.with_file_name("status.toml"))
}

fn write(s: &Status) {
    if let Some(p) = path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = toml::to_string(s) {
            // Write then rename so the app never reads half a file.
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(tmp, p);
            }
        }
    }
}

pub fn write_waiting(secs: u32) {
    write(&Status { state: "waiting".into(), message: format!("Click your game: capturing the focused window in {secs} s"), ..Default::default() });
}

pub fn write_error(msg: &str) {
    write(&Status { state: "error".into(), message: msg.into(), ..Default::default() });
}

pub fn write_stopped() {
    write(&Status { state: "stopped".into(), message: "The game window closed".into(), ..Default::default() });
}

#[derive(Default)]
pub struct Stats {
    pub gpu: String,
    pub motion: String,
    pub target: String,
    pub input: (u32, u32),
    pub output: (u32, u32),
    pub per_capture: u32,
    pub scene_cuts: u64,
    captures: u32,
    outputs: u32,
    since: Option<Instant>,
}

impl Stats {
    pub fn count_capture(&mut self, _t: Instant) {
        self.captures += 1;
    }

    pub fn count_output(&mut self, _t: Instant) {
        self.outputs += 1;
    }

    pub fn maybe_write(&mut self, _settings: &Settings) {
        let now = Instant::now();
        let since = *self.since.get_or_insert(now);
        let secs = (now - since).as_secs_f32();
        if secs < 1.0 {
            return;
        }
        let s = Status {
            state: "running".into(),
            message: String::new(),
            target: self.target.clone(),
            gpu: self.gpu.clone(),
            capture_fps: self.captures as f32 / secs,
            output_fps: self.outputs as f32 / secs,
            input: self.input,
            output: self.output,
            motion: self.motion.clone(),
            per_capture: self.per_capture,
            scene_cuts: self.scene_cuts,
        };
        write(&s);
        self.captures = 0;
        self.outputs = 0;
        self.since = Some(now);
    }
}
