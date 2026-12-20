// Turns the optical flow engine's S10.5 fixed-point vectors into a float flow
// texture (pixels of luma level 0), the format the interpolation shader reads.
// SPDX-License-Identifier: GPL-3.0-or-later

struct Params {
    grid: vec2<u32>,
    _pad: vec2<u32>,
};

@group(0) @binding(0) var<storage, read> src: array<u32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var<uniform> p: Params;

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= p.grid.x || gid.y >= p.grid.y) { return; }
    let w = src[gid.y * p.grid.x + gid.x];
    let x = f32((bitcast<i32>(w << 16u)) >> 16u) / 32.0;
    let y = f32(bitcast<i32>(w) >> 16u) / 32.0;
    textureStore(dst, vec2<i32>(gid.xy), vec4<f32>(x, y, 0.0, 1.0));
}
