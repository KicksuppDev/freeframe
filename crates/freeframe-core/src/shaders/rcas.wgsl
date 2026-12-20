// FSR 1 RCAS (Robust Contrast Adaptive Sharpening), ported to WGSL for FreeFrame.
//
// Derived from AMD FidelityFX Super Resolution 1 (ffx_fsr1.h).
// Copyright (c) 2021 Advanced Micro Devices, Inc. All rights reserved.
// Licensed under the MIT License; see THIRD_PARTY_LICENSES.md.

struct Params {
    size: vec2<f32>,
    // exp2(-sharpness_stops); 1.0 is the strongest setting.
    sharpness: f32,
    denoise: f32,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> p: Params;

const RCAS_LIMIT: f32 = 0.25 - (1.0 / 16.0);

fn tap(c: vec2<i32>) -> vec3<f32> {
    let maxc = vec2<i32>(p.size) - vec2<i32>(1, 1);
    return textureLoad(src, clamp(c, vec2<i32>(0, 0), maxc), 0).rgb;
}

fn luma(c: vec3<f32>) -> f32 {
    return c.b * 0.5 + (c.r * 0.5 + c.g);
}

fn max3(v: vec3<f32>) -> f32 { return max(v.x, max(v.y, v.z)); }

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (f32(gid.x) >= p.size.x || f32(gid.y) >= p.size.y) { return; }
    let ip = vec2<i32>(gid.xy);

    //    b
    //  d e f
    //    h
    let b = tap(ip + vec2<i32>(0, -1));
    let d = tap(ip + vec2<i32>(-1, 0));
    let e = tap(ip);
    let f = tap(ip + vec2<i32>(1, 0));
    let h = tap(ip + vec2<i32>(0, 1));

    let bl = luma(b); let dl = luma(d); let el = luma(e); let fl = luma(f); let hl = luma(h);

    // Noise detection: soften the effect on noisy pixels (grain, dithering).
    var nz = 0.25 * bl + 0.25 * dl + 0.25 * fl + 0.25 * hl - el;
    let lmax = max(max(max(bl, dl), max(el, fl)), hl);
    let lmin = min(min(min(bl, dl), min(el, fl)), hl);
    nz = clamp(abs(nz) / max(lmax - lmin, 1.0e-5), 0.0, 1.0);
    nz = -0.5 * nz + 1.0;

    let mn4 = min(min(b, d), min(f, h));
    let mx4 = max(max(b, d), max(f, h));
    let hit_min = mn4 / max(4.0 * mx4, vec3<f32>(1.0e-5));
    let hit_max = (vec3<f32>(1.0) - mx4) / min(4.0 * mn4 - vec3<f32>(4.0), vec3<f32>(-1.0e-5));
    let lobe_rgb = max(-hit_min, hit_max);
    var lobe = max(-RCAS_LIMIT, min(max3(lobe_rgb), 0.0)) * p.sharpness;
    if (p.denoise > 0.5) {
        lobe = lobe * nz;
    }
    let rcp_l = 1.0 / (4.0 * lobe + 1.0);
    let pix = (lobe * (b + d + h + f) + e) * rcp_l;
    textureStore(dst, ip, vec4<f32>(clamp(pix, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0));
}
