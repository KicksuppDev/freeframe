// SPDX-License-Identifier: GPL-3.0-or-later
// Neighbour propagation: each block re-tests its 8 neighbours' vectors on its
// own pixels and keeps whichever matches best. This spreads good vectors into
// blocks that picked a wrong one, while keeping thin detail (like a line of
// text) that a plain median filter would erase.

const BLOCK: i32 = 4;
const HALF_PATCH: i32 = 4;

struct Params {
    level_size: vec2<i32>,
    grid_size: vec2<i32>,
};

@group(0) @binding(0) var luma_a: texture_2d<f32>;
@group(0) @binding(1) var luma_b: texture_2d<f32>;
@group(0) @binding(2) var src_flow: texture_2d<f32>;
@group(0) @binding(3) var dst_flow: texture_storage_2d<rgba16float, write>;
@group(0) @binding(4) var<uniform> p: Params;

fn la(c: vec2<i32>) -> f32 {
    return textureLoad(luma_a, clamp(c, vec2<i32>(0), p.level_size - vec2<i32>(1)), 0).r;
}

fn lb(c: vec2<i32>) -> f32 {
    return textureLoad(luma_b, clamp(c, vec2<i32>(0), p.level_size - vec2<i32>(1)), 0).r;
}

fn sad(center: vec2<i32>, v: vec2<i32>) -> f32 {
    var s = 0.0;
    for (var y = -HALF_PATCH; y < HALF_PATCH; y = y + 1) {
        for (var x = -HALF_PATCH; x < HALF_PATCH; x = x + 1) {
            let o = vec2<i32>(x, y);
            s = s + abs(la(center + o) - lb(center + o + v));
        }
    }
    return s / f32(4 * HALF_PATCH * HALF_PATCH);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let g = vec2<i32>(gid.xy);
    if (g.x >= p.grid_size.x || g.y >= p.grid_size.y) { return; }
    let center = g * BLOCK + vec2<i32>(BLOCK / 2);
    let own = textureLoad(src_flow, g, 0);
    var best = own.xy;
    // Small bias towards the block's own vector so ties keep it.
    var best_cost = own.z - 0.002;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            if (x == 0 && y == 0) { continue; }
            let n = textureLoad(src_flow, clamp(g + vec2<i32>(x, y), vec2<i32>(0), p.grid_size - vec2<i32>(1)), 0).xy;
            let c = sad(center, vec2<i32>(round(n)));
            if (c < best_cost) { best_cost = c; best = n; }
        }
    }
    textureStore(dst_flow, g, vec4<f32>(best, max(best_cost, 0.0), 1.0));
}
