// Motion-compensated frame interpolation.
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Given frames A (time 0) and B (time 1) at output resolution and the flows
// A->B and B->A, builds the frame at time t. The intermediate flows use the
// linear-motion approximation from "Super SloMo" (Jiang et al., 2018):
//   F_t0 = -(1-t) t F_01 + t^2 F_10
//   F_t1 = (1-t)^2 F_01 - t (1-t) F_10
// Each warped sample is weighted by how consistent the forward and backward
// flows are at its source, which down-weights occluded areas.

struct Params {
    out_size: vec2<f32>,
    level0_size: vec2<f32>,
    grid_size: vec2<f32>,
    t: f32,
    sigma: f32,      // consistency tolerance in output pixels
    debug: u32,      // 1 = visualise the flow instead of interpolating
    keep_static: u32, // 1 = don't move pixels that are the same in both frames (HUD)
    _pad1: u32,
    _pad2: u32,
};

@group(0) @binding(0) var frame_a: texture_2d<f32>;
@group(0) @binding(1) var frame_b: texture_2d<f32>;
@group(0) @binding(2) var flow_ab: texture_2d<f32>;
@group(0) @binding(3) var flow_ba: texture_2d<f32>;
@group(0) @binding(4) var dst: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(5) var<uniform> p: Params;
@group(0) @binding(6) var lin: sampler;

// Flow at an output-pixel position, converted to output pixels.
fn flow(tex: texture_2d<f32>, pos: vec2<f32>) -> vec2<f32> {
    let q = pos / p.out_size * p.level0_size;  // level-0 pixels
    let guv = (q / 4.0) / p.grid_size;          // BLOCK = 4
    let v = textureSampleLevel(tex, lin, guv, 0.0).xy;
    return v * (p.out_size / p.level0_size);
}

fn sample(tex: texture_2d<f32>, pos: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(tex, lin, pos / p.out_size, 0.0).rgb;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let op = vec2<f32>(gid.xy);
    if (op.x >= p.out_size.x || op.y >= p.out_size.y) { return; }
    let pos = op + vec2<f32>(0.5);
    let t = p.t;

    let f01 = flow(flow_ab, pos);
    let f10 = flow(flow_ba, pos);

    if (p.debug == 1u) {
        let m = f01 / 32.0;
        textureStore(dst, vec2<i32>(gid.xy), vec4<f32>(0.5 + 0.5 * clamp(m.x, -1.0, 1.0), 0.5 + 0.5 * clamp(m.y, -1.0, 1.0), 0.5, 1.0));
        return;
    }

    let ft0 = -(1.0 - t) * t * f01 + t * t * f10;
    let ft1 = (1.0 - t) * (1.0 - t) * f01 - t * (1.0 - t) * f10;

    let qa = pos + ft0;
    let qb = pos + ft1;
    let ca = sample(frame_a, qa);
    let cb = sample(frame_b, qb);

    // Forward-backward consistency at each source position.
    let fa = flow(flow_ab, qa);
    let err_a = length(fa + flow(flow_ba, qa + fa));
    let fb = flow(flow_ba, qb);
    let err_b = length(fb + flow(flow_ab, qb + fb));

    let s2 = p.sigma * p.sigma;
    let wa = (1.0 - t) / (1.0 + err_a * err_a / s2);
    let wb = t / (1.0 + err_b * err_b / s2);
    var c = (ca * wa + cb * wb) / max(wa + wb, 1.0e-5);

    // HUD and other still overlays: where a small neighbourhood is identical
    // in both frames, nothing moved there, so show it as it is instead of
    // dragging it along with the motion of the scene behind it.
    if (p.keep_static == 1u) {
        var diff = 0.0;
        for (var dy = -1; dy <= 1; dy = dy + 1) {
            for (var dx = -1; dx <= 1; dx = dx + 1) {
                let q = pos + vec2<f32>(f32(dx), f32(dy)) * 2.0;
                let d = abs(sample(frame_a, q) - sample(frame_b, q));
                diff = max(diff, max(d.r, max(d.g, d.b)));
            }
        }
        let still = 1.0 - smoothstep(2.0 / 255.0, 6.0 / 255.0, diff);
        c = mix(c, sample(frame_a, pos), still);
    }
    textureStore(dst, vec2<i32>(gid.xy), vec4<f32>(c, 1.0));
}
