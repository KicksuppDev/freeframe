// Luma pyramid for motion estimation.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// `from_color`: colour frame -> luma at half resolution (2x2 box filter).
// `down`:       luma level -> next level at half resolution.

struct Params {
    src_size: vec2<u32>,
    dst_size: vec2<u32>,
};

@group(0) @binding(0) var src_color: texture_2d<f32>;
@group(0) @binding(1) var dst: texture_storage_2d<r32float, write>;
@group(0) @binding(2) var<uniform> p: Params;

fn lum(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

fn load_c(c: vec2<i32>) -> f32 {
    let maxc = vec2<i32>(p.src_size) - vec2<i32>(1);
    return lum(textureLoad(src_color, clamp(c, vec2<i32>(0), maxc), 0).rgb);
}

@compute @workgroup_size(8, 8, 1)
fn from_color(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= p.dst_size.x || gid.y >= p.dst_size.y) { return; }
    let s = vec2<i32>(gid.xy) * 2;
    let v = 0.25 * (load_c(s) + load_c(s + vec2<i32>(1, 0)) + load_c(s + vec2<i32>(0, 1)) + load_c(s + vec2<i32>(1, 1)));
    textureStore(dst, vec2<i32>(gid.xy), vec4<f32>(v, 0.0, 0.0, 1.0));
}
