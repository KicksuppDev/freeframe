//! Try FreeFrame's upscaling and frame generation on still images.
// SPDX-License-Identifier: GPL-3.0-or-later

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use freeframe_core::{read_rgba, FlowQuality, FrameGenMode, Gpu, Processor, ScalingMode, Settings};
use std::time::Instant;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Clone, Copy, ValueEnum)]
enum Mode { Fsr, Nis, Bilinear, Nearest }

#[derive(Clone, Copy, ValueEnum)]
enum Quality { Performance, Balanced, Quality }

#[derive(Subcommand)]
enum Cmd {
    /// Upscale one image.
    Upscale {
        input: String,
        output: String,
        #[arg(long, default_value_t = 2.0)]
        scale: f32,
        #[arg(long, value_enum, default_value_t = Mode::Fsr)]
        mode: Mode,
        /// 0 = no sharpening, 1 = strongest.
        #[arg(long, default_value_t = 0.5)]
        sharpness: f32,
    },
    /// Generate the in-between frame(s) of two consecutive frames.
    Interp {
        frame_a: String,
        frame_b: String,
        /// Output file prefix; writes <prefix>_1.png, <prefix>_2.png ...
        output: String,
        #[arg(long, default_value_t = 2)]
        multiplier: u32,
        #[arg(long, default_value_t = 1.0)]
        scale: f32,
        #[arg(long, value_enum, default_value_t = Quality::Balanced)]
        quality: Quality,
        /// Write the motion field instead of the generated frame.
        #[arg(long)]
        debug_flow: bool,
        /// Turn off keeping still parts (HUD) sharp.
        #[arg(long)]
        no_keep_hud: bool,
    },
    /// Make a pair of test frames with known motion from any image.
    Synth {
        input: String,
        output_prefix: String,
        /// Background pan in pixels per frame.
        #[arg(long, default_value_t = 6)]
        pan: i32,
        /// Moving square speed in pixels per frame.
        #[arg(long, default_value_t = 24)]
        speed: i32,
    },
    /// Time the full pipeline at a given resolution.
    Bench {
        #[arg(long, default_value_t = 1280)]
        width: u32,
        #[arg(long, default_value_t = 720)]
        height: u32,
        #[arg(long, default_value_t = 1.5)]
        scale: f32,
        #[arg(long, default_value_t = 2)]
        multiplier: u32,
        #[arg(long, default_value_t = 20)]
        frames: u32,
    },
}

fn load(path: &str) -> Result<image::RgbaImage> {
    Ok(image::open(path).with_context(|| format!("open {path}"))?.to_rgba8())
}

fn save(path: &str, size: (u32, u32), data: Vec<u8>) -> Result<()> {
    image::RgbaImage::from_raw(size.0, size.1, data).context("bad size")?.save(path).with_context(|| format!("write {path}"))
}

fn fg(m: u32) -> FrameGenMode {
    match m { 0 | 1 => FrameGenMode::Off, 2 => FrameGenMode::X2, 3 => FrameGenMode::X3, _ => FrameGenMode::X4 }
}

fn scaled(size: (u32, u32), s: f32) -> (u32, u32) {
    (((size.0 as f32) * s).round() as u32, ((size.1 as f32) * s).round() as u32)
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let gpu = Gpu::headless()?;
    eprintln!("GPU: {}", gpu.adapter_name());
    let fmt = wgpu::TextureFormat::Rgba8Unorm;
    match cli.cmd {
        Cmd::Upscale { input, output, scale, mode, sharpness } => {
            let img = load(&input)?;
            let settings = Settings {
                scaling: match mode { Mode::Fsr => ScalingMode::Fsr1, Mode::Nis => ScalingMode::Nis, Mode::Bilinear => ScalingMode::Bilinear, Mode::Nearest => ScalingMode::Nearest },
                sharpness,
                frame_gen: FrameGenMode::Off,
                ..Default::default()
            };
            let ins = img.dimensions();
            let outs = scaled(ins, scale);
            let mut p = Processor::new(&gpu, &settings, ins, outs, fmt);
            p.upload(&gpu.queue, &img, ins.0 * 4);
            let mut enc = gpu.device.create_command_encoder(&Default::default());
            let n = p.process(&gpu, &mut enc);
            gpu.queue.submit(Some(enc.finish()));
            save(&output, outs, read_rgba(&gpu, p.frame_texture(0, n)))?;
            eprintln!("wrote {output} ({}x{})", outs.0, outs.1);
        }
        Cmd::Interp { frame_a, frame_b, output, multiplier, scale, quality, debug_flow, no_keep_hud } => {
            let a = load(&frame_a)?;
            let b = load(&frame_b)?;
            anyhow::ensure!(a.dimensions() == b.dimensions(), "frames must be the same size");
            let settings = Settings {
                scaling: if scale > 1.0 { ScalingMode::Fsr1 } else { ScalingMode::Off },
                frame_gen: fg(multiplier.max(2)),
                flow_quality: match quality { Quality::Performance => FlowQuality::Performance, Quality::Balanced => FlowQuality::Balanced, Quality::Quality => FlowQuality::Quality },
                debug_flow,
                keep_hud_sharp: !no_keep_hud,
                ..Default::default()
            };
            let ins = a.dimensions();
            let outs = if scale > 1.0 { scaled(ins, scale) } else { ins };
            let mut p = Processor::new(&gpu, &settings, ins, outs, fmt);
            for img in [&a, &b] {
                p.upload(&gpu.queue, img, ins.0 * 4);
                let mut enc = gpu.device.create_command_encoder(&Default::default());
                let n = p.process(&gpu, &mut enc);
                gpu.queue.submit(Some(enc.finish()));
                if n > 1 {
                    for i in 0..n - 1 {
                        let path = format!("{output}_{}.png", i + 1);
                        save(&path, outs, read_rgba(&gpu, p.frame_texture(i, n)))?;
                        eprintln!("wrote {path}");
                    }
                }
            }
        }
        Cmd::Synth { input, output_prefix, pan, speed } => {
            let src = load(&input)?;
            let (w, h) = src.dimensions();
            let (w, h) = (w - 3 * pan.unsigned_abs() - 4, h - 4);
            let square = (h / 4).max(8);
            for f in 0..3i32 {
                let mut out = image::RgbaImage::new(w, h);
                for y in 0..h {
                    for x in 0..w {
                        let sx = (x as i32 + pan.abs() + f * pan) as u32;
                        out.put_pixel(x, y, *src.get_pixel(sx, y));
                    }
                }
                // A checkered square moving right: lets you see ghosting.
                let x0 = (w / 4) as i32 + f * speed;
                let y0 = (h / 2 - square / 2) as i32;
                for y in 0..square as i32 {
                    for x in 0..square as i32 {
                        // Textured (not repeating) so motion is unambiguous: an inverted
                        // crop of the source with a bright border.
                        let border = x < 3 || y < 3 || x >= square as i32 - 3 || y >= square as i32 - 3;
                        let s = src.get_pixel((x as u32 + 40) % src.width(), (y as u32 + 40) % src.height());
                        let c = if border { [250, 200, 40, 255] } else { [255 - s[0], 255 - s[1] / 2, 255 - s[2] / 3, 255] };
                        let (px, py) = (x0 + x, y0 + y);
                        if px >= 0 && (px as u32) < w {
                            out.put_pixel(px as u32, py as u32, image::Rgba(c));
                        }
                    }
                }
                // A still "HUD" panel in the corner, the same in every frame.
                for y in 0..(h / 6) {
                    for x in 0..(w / 4) {
                        let s = src.get_pixel((x + 7) % src.width(), (y + h / 2) % src.height());
                        let border = x < 2 || y < 2 || x + 2 >= w / 4 || y + 2 >= h / 6;
                        let c = if border { image::Rgba([255, 255, 255, 255]) } else { image::Rgba([s[1], s[0], 255 - s[2], 255]) };
                        out.put_pixel(x + 16, y + 16, c);
                    }
                }
                let path = format!("{output_prefix}_{f}.png");
                out.save(&path)?;
                eprintln!("wrote {path} (frame {f}; frame 1 is the true middle of 0 and 2)");
            }
        }
        Cmd::Bench { width, height, scale, multiplier, frames } => {
            let settings = Settings { frame_gen: fg(multiplier), ..Default::default() };
            let ins = (width, height);
            let outs = scaled(ins, scale);
            let mut p = Processor::new(&gpu, &settings, ins, outs, fmt);
            let data: Vec<u8> = (0..width * height * 4).map(|i| (i * 2654435761u32 >> 24) as u8).collect();
            let start = Instant::now();
            for _ in 0..frames {
                p.upload(&gpu.queue, &data, width * 4);
                let mut enc = gpu.device.create_command_encoder(&Default::default());
                p.process(&gpu, &mut enc);
                gpu.queue.submit(Some(enc.finish()));
                gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok();
            }
            let ms = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
            println!("{}x{} -> {}x{}, {multiplier}x: {ms:.2} ms per captured frame", ins.0, ins.1, outs.0, outs.1);
        }
    }
    Ok(())
}
