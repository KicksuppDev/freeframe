//! User settings shared by the settings app and the overlay.
// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScalingMode {
    /// Show the captured frame at its own size, centred.
    Off,
    /// Nearest neighbour; sharp pixels for pixel-art games.
    Nearest,
    /// Smooth bilinear filtering.
    Bilinear,
    /// AMD FidelityFX Super Resolution 1 (EASU + RCAS).
    Fsr1,
    /// NVIDIA Image Scaling (1x to 2x, with its own sharpening).
    Nis,
}

impl ScalingMode {
    pub const ALL: [ScalingMode; 5] = [Self::Nis, Self::Fsr1, Self::Bilinear, Self::Nearest, Self::Off];
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Nearest => "Integer / nearest",
            Self::Bilinear => "Bilinear",
            Self::Fsr1 => "AMD FSR 1",
            Self::Nis => "NVIDIA Image Scaling (NIS)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FrameGenMode {
    Off,
    X2,
    X3,
    X4,
    /// As many frames per game frame (up to 4) as fit the screen's refresh rate.
    Auto,
}

impl FrameGenMode {
    pub const ALL: [FrameGenMode; 5] = [Self::Off, Self::X2, Self::X3, Self::X4, Self::Auto];
    /// How many frames are shown for every captured frame.
    pub fn multiplier(self) -> u32 {
        match self {
            Self::Off => 1,
            Self::X2 => 2,
            Self::X3 => 3,
            Self::X4 | Self::Auto => 4,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::X2 => "2x",
            Self::X3 => "3x",
            Self::X4 => "4x",
            Self::Auto => "Auto",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FlowQuality {
    /// Coarser motion search; cheapest.
    Performance,
    Balanced,
    /// Motion search at a finer resolution; best on fine detail.
    Quality,
}

impl FlowQuality {
    pub const ALL: [FlowQuality; 3] = [Self::Performance, Self::Balanced, Self::Quality];
    pub fn label(self) -> &'static str {
        match self {
            Self::Performance => "Performance",
            Self::Balanced => "Balanced",
            Self::Quality => "Quality",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub scaling: ScalingMode,
    /// Sharpening strength from 0 (off) to 1 (strongest).
    pub sharpness: f32,
    /// Fill the whole screen (keeping aspect ratio) instead of a fixed factor.
    pub fit_to_screen: bool,
    /// Used when `fit_to_screen` is off.
    pub scale_factor: f32,
    pub frame_gen: FrameGenMode,
    pub flow_quality: FlowQuality,
    /// Wait for the display's refresh (less tearing, a little more latency).
    pub vsync: bool,
    pub show_fps: bool,
    /// Draw the motion field instead of the generated frames (for testing).
    pub debug_flow: bool,
    /// Seconds to wait after "Scale" before capturing, so you can click the game.
    pub start_delay_secs: u32,
    /// Look for a newer version on GitHub when the app opens.
    pub check_updates: bool,
    /// Hide the real cursor and draw it on the upscaled picture where it
    /// really is over the game, so clicks land where you see them.
    pub scale_cursor: bool,
    /// Graphics card name; empty = automatic (NVIDIA first).
    pub gpu: String,
    /// Estimate motion on the optical flow engine of NVIDIA RTX 30+ cards
    /// (experimental; falls back to the shader version when unavailable).
    pub hardware_flow: bool,
    /// Keep the mouse inside the game window while the game has focus.
    pub confine_cursor: bool,
    /// Show parts of the picture that didn't change (HUD, menus, subtitles)
    /// as they are in generated frames, instead of moving them with the scene.
    pub keep_hud_sharp: bool,
    /// Ctrl+Alt+S starts scaling on the focused game and stops it again.
    pub hotkey: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            scaling: ScalingMode::Nis,
            sharpness: 0.5,
            fit_to_screen: true,
            scale_factor: 1.5,
            frame_gen: FrameGenMode::X2,
            flow_quality: FlowQuality::Balanced,
            vsync: true,
            show_fps: true,
            debug_flow: false,
            start_delay_secs: 3,
            check_updates: true,
            scale_cursor: true,
            gpu: String::new(),
            hardware_flow: false,
            confine_cursor: true,
            keep_hud_sharp: true,
            hotkey: true,
        }
    }
}

impl Settings {
    pub fn config_path() -> Result<PathBuf> {
        let dirs = directories::ProjectDirs::from("org", "FreeFrame", "freeframe")
            .context("could not find a config folder")?;
        Ok(dirs.config_dir().join("settings.toml"))
    }

    pub fn load() -> Settings {
        Self::config_path()
            .ok()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|s| toml::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::config_path()?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, toml::to_string_pretty(self)?)?;
        Ok(())
    }

    /// RCAS sharpness constant: exp2(-stops), stops 0 = strongest.
    pub(crate) fn rcas_constant(&self) -> f32 {
        let stops = (1.0 - self.sharpness.clamp(0.0, 1.0)) * 2.0;
        (-stops).exp2()
    }

    /// Output size for an input of `input` shown on a screen of `screen`.
    pub fn output_size(&self, input: (u32, u32), screen: (u32, u32)) -> (u32, u32) {
        if self.scaling == ScalingMode::Off {
            return input;
        }
        let (iw, ih) = (input.0.max(1) as f32, input.1.max(1) as f32);
        let factor = if self.fit_to_screen {
            (screen.0 as f32 / iw).min(screen.1 as f32 / ih)
        } else {
            self.scale_factor.clamp(1.0, 4.0)
        };
        let factor = if self.scaling == ScalingMode::Nearest && self.fit_to_screen {
            factor.floor().max(1.0)
        } else {
            factor
        };
        (((iw * factor).round() as u32).max(1), ((ih * factor).round() as u32).max(1))
    }
}
