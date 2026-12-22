// SPDX-License-Identifier: GPL-3.0-or-later
//! End-to-end checks of the GPU pipeline. They skip when no GPU (or software
//! Vulkan such as lavapipe) is available.

use freeframe_core::{read_rgba, FrameGenMode, Gpu, Processor, ScalingMode, Settings};

fn gpu() -> Option<Gpu> {
    match Gpu::headless() {
        Ok(g) => Some(g),
        Err(e) => {
            eprintln!("skipping: {e}");
            None
        }
    }
}

/// Smooth, non-repeating test pattern.
fn pattern(w: u32, h: u32, shift: f32) -> Vec<u8> {
    let mut v = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 + shift;
            let fy = y as f32;
            let a = (fx * 0.11).sin() * (fy * 0.07).cos() + (fx * 0.031 + fy * 0.053).sin() + ((fx + fy) * 0.019).cos() * 0.7;
            let c = ((a + 2.7) / 5.4 * 255.0).clamp(0.0, 255.0) as u8;
            v.extend_from_slice(&[c, 255 - c, (c / 2).wrapping_add(60), 255]);
        }
    }
    v
}

fn mae(a: &[u8], b: &[u8], w: u32, h: u32, margin: u32) -> f32 {
    let mut s = 0.0;
    let mut n = 0.0;
    for y in margin..h - margin {
        for x in margin..w - margin {
            for c in 0..3 {
                let i = ((y * w + x) * 4 + c) as usize;
                s += (a[i] as f32 - b[i] as f32).abs();
                n += 1.0;
            }
        }
    }
    s / n
}

#[test]
fn fsr_keeps_flat_colour_flat() {
    let Some(gpu) = gpu() else { return };
    let (w, h) = (64, 48);
    let data: Vec<u8> = (0..w * h).flat_map(|_| [90u8, 140, 200, 255]).collect();
    let settings = Settings { scaling: ScalingMode::Fsr1, frame_gen: FrameGenMode::Off, ..Default::default() };
    let mut p = Processor::new(&gpu, &settings, (w, h), (96, 72), wgpu::TextureFormat::Rgba8Unorm);
    p.upload(&gpu.queue, &data, w * 4);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    let n = p.process(&gpu, &mut enc);
    gpu.queue.submit(Some(enc.finish()));
    let out = read_rgba(&gpu, p.frame_texture(0, n));
    for px in out.chunks(4) {
        assert!((px[0] as i32 - 90).abs() <= 1 && (px[1] as i32 - 140).abs() <= 1 && (px[2] as i32 - 200).abs() <= 1, "{px:?}");
    }
}

#[test]
fn generated_frame_follows_motion() {
    let Some(gpu) = gpu() else { return };
    let (w, h) = (320, 240);
    let a = pattern(w, h, 0.0);
    let b = pattern(w, h, 12.0);
    let truth = pattern(w, h, 6.0);
    let settings = Settings { scaling: ScalingMode::Off, frame_gen: FrameGenMode::X2, ..Default::default() };
    let mut p = Processor::new(&gpu, &settings, (w, h), (w, h), wgpu::TextureFormat::Rgba8Unorm);
    let mut n = 0;
    for f in [&a, &b] {
        p.upload(&gpu.queue, f, w * 4);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        n = p.process(&gpu, &mut enc);
        gpu.queue.submit(Some(enc.finish()));
    }
    assert_eq!(n, 2, "one generated frame plus the real one");
    let mid = read_rgba(&gpu, p.frame_texture(0, n));
    let blend: Vec<u8> = a.iter().zip(&b).map(|(x, y)| ((*x as u16 + *y as u16) / 2) as u8).collect();
    let err = mae(&mid, &truth, w, h, 24);
    let blend_err = mae(&blend, &truth, w, h, 24);
    eprintln!("generated error {err:.2}, plain blend error {blend_err:.2}");
    assert!(err < blend_err * 0.5, "generated {err} vs blend {blend_err}");
}

#[test]
fn nis_keeps_flat_colour_flat() {
    let Some(gpu) = gpu() else { return };
    let (w, h) = (64, 48);
    let data: Vec<u8> = (0..w * h).flat_map(|_| [90u8, 140, 200, 255]).collect();
    let settings = Settings { scaling: ScalingMode::Nis, frame_gen: FrameGenMode::Off, ..Default::default() };
    let mut p = Processor::new(&gpu, &settings, (w, h), (96, 72), wgpu::TextureFormat::Rgba8Unorm);
    p.upload(&gpu.queue, &data, w * 4);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    let n = p.process(&gpu, &mut enc);
    gpu.queue.submit(Some(enc.finish()));
    let out = read_rgba(&gpu, p.frame_texture(0, n));
    for px in out.chunks(4) {
        assert!((px[0] as i32 - 90).abs() <= 2 && (px[1] as i32 - 140).abs() <= 2 && (px[2] as i32 - 200).abs() <= 2, "{px:?}");
    }
}

#[test]
fn hardware_flow_setting_falls_back_to_shaders() {
    let Some(gpu) = gpu() else { return };
    let (w, h) = (320, 240);
    let settings = Settings { scaling: ScalingMode::Off, frame_gen: FrameGenMode::X2, hardware_flow: true, ..Default::default() };
    let mut p = Processor::new(&gpu, &settings, (w, h), (w, h), wgpu::TextureFormat::Rgba8Unorm);
    let a = pattern(w, h, 0.0);
    let b = pattern(w, h, 12.0);
    let mut n = 0;
    for f in [&a, &b] {
        p.upload(&gpu.queue, f, w * 4);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        n = p.process(&gpu, &mut enc);
        gpu.queue.submit(Some(enc.finish()));
    }
    // Without an RTX card the shader path must still produce generated frames.
    if !p.uses_hardware_flow() {
        assert_eq!(n, 2);
    }
}

fn run(gpu: &freeframe_core::Gpu, p: &mut Processor, frames: &[&Vec<u8>], w: u32) -> u32 {
    let mut n = 0;
    for f in frames {
        p.upload(&gpu.queue, f, w * 4);
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        n = p.process(gpu, &mut enc);
        gpu.queue.submit(Some(enc.finish()));
    }
    n
}

#[test]
fn no_frames_are_generated_across_a_scene_cut() {
    let Some(gpu) = gpu() else { return };
    let (w, h) = (320, 240);
    let settings = Settings { scaling: ScalingMode::Off, frame_gen: FrameGenMode::X2, ..Default::default() };
    let mut p = Processor::new(&gpu, &settings, (w, h), (w, h), wgpu::TextureFormat::Rgba8Unorm);
    let a = pattern(w, h, 0.0);
    // A different shot: dark, with a bright band.
    let cut: Vec<u8> = (0..w * h).flat_map(|i| if (i / w) % 60 < 8 { [240u8, 240, 240, 255] } else { [10u8, 12, 20, 255] }).collect();
    assert_eq!(run(&gpu, &mut p, &[&a, &cut], w), 1, "a cut shows the new frame alone");
    assert_eq!(p.scene_cuts, 1);
    // Ordinary motion right after still generates frames.
    let mut p = Processor::new(&gpu, &settings, (w, h), (w, h), wgpu::TextureFormat::Rgba8Unorm);
    let b = pattern(w, h, 12.0);
    assert_eq!(run(&gpu, &mut p, &[&a, &b], w), 2);
    assert_eq!(p.scene_cuts, 0, "panning is not a cut");
}

#[test]
fn auto_mode_changes_frames_per_capture() {
    let Some(gpu) = gpu() else { return };
    let (w, h) = (320, 240);
    let settings = Settings { scaling: ScalingMode::Off, frame_gen: FrameGenMode::Auto, ..Default::default() };
    let mut p = Processor::new(&gpu, &settings, (w, h), (w, h), wgpu::TextureFormat::Rgba8Unorm);
    assert_eq!(p.max_per_capture(), 4);
    let a = pattern(w, h, 0.0);
    let b = pattern(w, h, 12.0);
    let truth = pattern(w, h, 6.0);
    p.set_per_capture(2);
    assert_eq!(run(&gpu, &mut p, &[&a, &b], w), 2);
    // Frame 0 of 2 is the halfway point.
    let mid = read_rgba(&gpu, p.frame_texture(0, 2));
    let blend: Vec<u8> = a.iter().zip(&b).map(|(x, y)| ((*x as u16 + *y as u16) / 2) as u8).collect();
    assert!(mae(&mid, &truth, w, h, 24) < mae(&blend, &truth, w, h, 24) * 0.5);
    p.set_per_capture(3);
    let c = pattern(w, h, 24.0);
    assert_eq!(run(&gpu, &mut p, &[&c], w), 3);
    p.set_per_capture(1);
    assert_eq!(run(&gpu, &mut p, &[&a], w), 1);
}
