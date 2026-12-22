// Hierarchical block-matching optical flow, used for frame generation.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Each flow texel covers a BLOCK x BLOCK pixel block of its pyramid level and
// stores the motion (in pixels of that level) from frame A to frame B in .xy,
// and the matching cost in .z. A finer level starts from the coarser level's
// vectors (scaled by 2), tries the neighbours' vectors as candidates, then
// refines with a small local search. A smoothness term keeps the field
// coherent so that flat areas don't pick random vectors.

const BLOCK: i32 = 4;
const HALF_PATCH: i32 = 4; // 8x8 patch around the block centre

struct Params {
    level_size: vec2<i32>,
    grid_size: vec2<i32>,
    parent_grid: vec2<i32>,
    coarse: u32,      // 1 = no parent level, do a full search
    radius: i32,      // full search radius at the coarsest level
    lambda: f32,      // smoothness weight
    refine_steps: u32,
};

@group(0) @binding(0) var luma_a: texture_2d<f32>;
@group(0) @binding(1) var luma_b: texture_2d<f32>;
@group(0) @binding(2) var parent: texture_2d<f32>;
@group(0) @binding(3) var out_flow: texture_storage_2d<rgba16float, write>;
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

fn cost(center: vec2<i32>, v: vec2<i32>, pred: vec2<f32>) -> f32 {
    let d = abs(vec2<f32>(v) - pred);
    return sad(center, v) + p.lambda * (d.x + d.y);
}

fn parent_vec(g: vec2<i32>) -> vec2<f32> {
    let pg = clamp(g, vec2<i32>(0), p.parent_grid - vec2<i32>(1));
    return textureLoad(parent, pg, 0).xy * 2.0;
}

@compute @workgroup_size(8, 8, 1)
fn search(@builtin(global_invocation_id) gid: vec3<u32>) {
    let g = vec2<i32>(gid.xy);
    if (g.x >= p.grid_size.x || g.y >= p.grid_size.y) { return; }
    let center = g * BLOCK + vec2<i32>(BLOCK / 2);

    var best = vec2<i32>(0);
    var pred = vec2<f32>(0.0);
    var best_cost = 1.0e9;

    if (p.coarse == 1u) {
        for (var y = -p.radius; y <= p.radius; y = y + 1) {
            for (var x = -p.radius; x <= p.radius; x = x + 1) {
                let v = vec2<i32>(x, y);
                let c = cost(center, v, pred);
                if (c < best_cost) { best_cost = c; best = v; }
            }
        }
    } else {
        let pg = g / 2;
        pred = parent_vec(pg);
        best_cost = cost(center, vec2<i32>(0), pred);
        for (var y = -1; y <= 1; y = y + 1) {
            for (var x = -1; x <= 1; x = x + 1) {
                let cand = vec2<i32>(round(parent_vec(pg + vec2<i32>(x, y))));
                let c = cost(center, cand, pred);
                if (c < best_cost) { best_cost = c; best = cand; }
            }
        }
        // Local refinement: step to the best neighbour until nothing improves.
        for (var s = 0u; s < p.refine_steps; s = s + 1u) {
            var step_best = best;
            for (var y = -1; y <= 1; y = y + 1) {
                for (var x = -1; x <= 1; x = x + 1) {
                    if (x == 0 && y == 0) { continue; }
                    let cand = best + vec2<i32>(x, y);
                    let c = cost(center, cand, pred);
                    if (c < best_cost) { best_cost = c; step_best = cand; }
                }
            }
            if (all(step_best == best)) { break; }
            best = step_best;
        }
    }
    // Sub-pixel precision: fit the matching cost on each axis around the best whole-pixel vector. On the coarse levels used for
    // speed one pixel is 2-8 screen pixels, so this removes visible judder.
    let c0 = sad(center, best);
    let cxm = sad(center, best - vec2<i32>(1, 0));
    let cxp = sad(center, best + vec2<i32>(1, 0));
    let cym = sad(center, best - vec2<i32>(0, 1));
    let cyp = sad(center, best + vec2<i32>(0, 1));
    // The cost is a sum of absolute differences, which is V-shaped around
    // the true position, so fit a V (equal slopes) rather than a parabola.
    var sub = vec2<f32>(0.0);
    let dx = max(cxm, cxp) - c0;
    let dy = max(cym, cyp) - c0;
    if (dx > 1.0e-4) { sub.x = clamp(0.5 * (cxm - cxp) / dx, -0.5, 0.5); }
    if (dy > 1.0e-4) { sub.y = clamp(0.5 * (cym - cyp) / dy, -0.5, 0.5); }
    textureStore(out_flow, g, vec4<f32>(vec2<f32>(best) + sub, c0, 1.0));
}

