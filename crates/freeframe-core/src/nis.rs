//! NVIDIA Image Scaling (NIS) constants, ported from NVScalerUpdateConfig in
//! NIS_Config.h of the NVIDIA Image Scaling SDK v1.0.3.
// Copyright (c) 2022 NVIDIA CORPORATION & AFFILIATES. All rights reserved.
// Licensed under the MIT License; see THIRD_PARTY_LICENSES.md.

use bytemuck::{Pod, Zeroable};

/// NIS works one dispatch per 32x24 output block.
pub const BLOCK_WIDTH: u32 = 32;
pub const BLOCK_HEIGHT: u32 = 24;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default, Debug)]
pub struct NisConfig {
    pub k_detect_ratio: f32,
    pub k_detect_thres: f32,
    pub k_min_contrast_ratio: f32,
    pub k_ratio_norm: f32,
    pub k_contrast_boost: f32,
    pub k_eps: f32,
    pub k_sharp_start_y: f32,
    pub k_sharp_scale_y: f32,
    pub k_sharp_strength_min: f32,
    pub k_sharp_strength_scale: f32,
    pub k_sharp_limit_min: f32,
    pub k_sharp_limit_scale: f32,
    pub k_scale_x: f32,
    pub k_scale_y: f32,
    pub k_dst_norm_x: f32,
    pub k_dst_norm_y: f32,
    pub k_src_norm_x: f32,
    pub k_src_norm_y: f32,
    pub k_input_viewport_origin_x: u32,
    pub k_input_viewport_origin_y: u32,
    pub k_input_viewport_width: u32,
    pub k_input_viewport_height: u32,
    pub k_output_viewport_origin_x: u32,
    pub k_output_viewport_origin_y: u32,
    pub k_output_viewport_width: u32,
    pub k_output_viewport_height: u32,
    pub reserved0: f32,
    pub reserved1: f32,
}

/// NIS supports scale factors from 1x to 2x.
pub fn supports(input: (u32, u32), output: (u32, u32)) -> bool {
    let sx = input.0 as f32 / output.0 as f32;
    let sy = input.1 as f32 / output.1 as f32;
    (0.5..=1.0).contains(&sx) && (0.5..=1.0).contains(&sy)
}

/// SDR scaler constants for `sharpness` in 0..=1.
pub fn scaler_config(sharpness: f32, input: (u32, u32), output: (u32, u32)) -> NisConfig {
    let sharpness = sharpness.clamp(0.0, 1.0);
    let slider = sharpness - 0.5;
    let max_scale = if slider >= 0.0 { 1.25 } else { 1.75 };
    let min_scale = if slider >= 0.0 { 1.25 } else { 1.0 };
    let limit_scale = if slider >= 0.0 { 1.25 } else { 1.0 };

    let detect_ratio = 2.0 * 1127.0 / 1024.0;
    let detect_thres = 64.0 / 1024.0;
    let min_contrast_ratio = 2.0;
    let max_contrast_ratio = 10.0;
    let sharp_start_y = 0.45;
    let sharp_end_y = 0.9;
    let sharp_strength_min = (0.4f32 + slider * min_scale * 1.2).max(0.0);
    let sharp_strength_max = 1.6 + slider * max_scale * 1.8;
    let sharp_limit_min = (0.14f32 + slider * limit_scale * 0.32).max(0.1);
    let sharp_limit_max = 0.5 + slider * limit_scale * 0.6;

    NisConfig {
        k_detect_ratio: detect_ratio,
        k_detect_thres: detect_thres,
        k_min_contrast_ratio: min_contrast_ratio,
        k_ratio_norm: 1.0 / (max_contrast_ratio - min_contrast_ratio),
        k_contrast_boost: 1.0,
        k_eps: 1.0 / 255.0,
        k_sharp_start_y: sharp_start_y,
        k_sharp_scale_y: 1.0 / (sharp_end_y - sharp_start_y),
        k_sharp_strength_min: sharp_strength_min,
        k_sharp_strength_scale: sharp_strength_max - sharp_strength_min,
        k_sharp_limit_min: sharp_limit_min,
        k_sharp_limit_scale: sharp_limit_max - sharp_limit_min,
        k_scale_x: input.0 as f32 / output.0 as f32,
        k_scale_y: input.1 as f32 / output.1 as f32,
        k_dst_norm_x: 1.0 / output.0 as f32,
        k_dst_norm_y: 1.0 / output.1 as f32,
        k_src_norm_x: 1.0 / input.0 as f32,
        k_src_norm_y: 1.0 / input.1 as f32,
        k_input_viewport_origin_x: 0,
        k_input_viewport_origin_y: 0,
        k_input_viewport_width: input.0,
        k_input_viewport_height: input.1,
        k_output_viewport_origin_x: 0,
        k_output_viewport_origin_y: 0,
        k_output_viewport_width: output.0,
        k_output_viewport_height: output.1,
        reserved0: 0.0,
        reserved1: 0.0,
    }
}
