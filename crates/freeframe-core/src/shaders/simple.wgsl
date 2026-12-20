// Simple scalers: nearest (integer / pixel art) and bilinear. Also used as a
// plain copy when input and output sizes match.
// SPDX-License-Identifier: GPL-3.0-or-later

struct Params {
    in_size: vec2<f32>,
    out_size: vec2<f32>,
    mode: u32, // 0 = nearest, 1 = bilinear
    _pad0: u32,
    _pad1: u32,
    _pad2: u32,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> p: Params;
@group(0) @binding(3) var lin: sampler;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let op = vec2<f32>(gid.xy);
    if (op.x >= p.out_size.x || op.y >= p.out_size.y) { return; }
    let uv = (op + vec2<f32>(0.5)) / p.out_size;
    var c: vec4<f32>;
    if (p.mode == 0u) {
        let ip = vec2<i32>(floor(uv * p.in_size));
        c = textureLoad(src, clamp(ip, vec2<i32>(0), vec2<i32>(p.in_size) - vec2<i32>(1)), 0);
    } else {
        c = textureSampleLevel(src, lin, uv, 0.0);
    }
    textureStore(dst, vec2<i32>(gid.xy), vec4<f32>(c.rgb, 1.0));
}
