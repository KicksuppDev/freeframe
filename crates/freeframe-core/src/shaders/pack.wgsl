// Packs half-resolution luma (r32float) into bytes for the optical flow engine.
// SPDX-License-Identifier: GPL-3.0-or-later

struct Params {
    size: vec2<u32>,
    pitch_words: u32,
    _pad: u32,
};

@group(0) @binding(0) var luma: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> out: array<u32>;
@group(0) @binding(2) var<uniform> p: Params;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= p.pitch_words || gid.y >= p.size.y) { return; }
    var word = 0u;
    for (var i = 0u; i < 4u; i = i + 1u) {
        let x = min(gid.x * 4u + i, p.size.x - 1u);
        let v = textureLoad(luma, vec2<i32>(i32(x), i32(gid.y)), 0).r;
        word = word | (u32(round(clamp(v, 0.0, 1.0) * 255.0)) << (8u * i));
    }
    out[gid.y * p.pitch_words + gid.x] = word;
}
