// FSR 1 EASU (Edge Adaptive Spatial Upsampling), ported to WGSL for FreeFrame.
//
// Derived from AMD FidelityFX Super Resolution 1 (ffx_fsr1.h).
// Copyright (c) 2021 Advanced Micro Devices, Inc. All rights reserved.
// Licensed under the MIT License; see THIRD_PARTY_LICENSES.md.
//
// This is a straight fp32 port of FsrEasuF using 12 textureLoad taps
// instead of gathers. Input colours are treated as already gamma encoded,
// exactly like the reference implementation expects.

struct Params {
    in_size: vec2<f32>,
    out_size: vec2<f32>,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var dst: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var<uniform> p: Params;

fn tap(c: vec2<i32>) -> vec3<f32> {
    let maxc = vec2<i32>(p.in_size) - vec2<i32>(1, 1);
    return textureLoad(src, clamp(c, vec2<i32>(0, 0), maxc), 0).rgb;
}

fn luma(c: vec3<f32>) -> f32 {
    return c.b * 0.5 + (c.r * 0.5 + c.g);
}

// Accumulates direction and length for one of the four bilinear positions.
fn easu_set(w: f32, la: f32, lb: f32, lc: f32, ld: f32, le: f32,
            dir_in: vec2<f32>, len_in: f32) -> vec3<f32> {
    var dir = dir_in;
    var len = len_in;
    let dc = ld - lc;
    let cb = lc - lb;
    var len_x = max(abs(dc), abs(cb));
    len_x = 1.0 / max(len_x, 1.0e-8);
    let dir_x = ld - lb;
    dir.x = dir.x + dir_x * w;
    len_x = clamp(abs(dir_x) * len_x, 0.0, 1.0);
    len_x = len_x * len_x;
    len = len + len_x * w;

    let ec = le - lc;
    let ca = lc - la;
    var len_y = max(abs(ec), abs(ca));
    len_y = 1.0 / max(len_y, 1.0e-8);
    let dir_y = le - la;
    dir.y = dir.y + dir_y * w;
    len_y = clamp(abs(dir_y) * len_y, 0.0, 1.0);
    len_y = len_y * len_y;
    len = len + len_y * w;
    return vec3<f32>(dir, len);
}

struct Acc { c: vec3<f32>, w: f32 };

fn easu_tap(acc: Acc, off: vec2<f32>, dir: vec2<f32>, len2: vec2<f32>,
            lob: f32, clp: f32, c: vec3<f32>) -> Acc {
    var v = vec2<f32>(off.x * dir.x + off.y * dir.y, off.x * (-dir.y) + off.y * dir.x);
    v = v * len2;
    var d2 = v.x * v.x + v.y * v.y;
    d2 = min(d2, clp);
    var wb = (2.0 / 5.0) * d2 - 1.0;
    var wa = lob * d2 - 1.0;
    wb = wb * wb;
    wa = wa * wa;
    wb = (25.0 / 16.0) * wb - (25.0 / 16.0 - 1.0);
    let w = wb * wa;
    return Acc(acc.c + c * w, acc.w + w);
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let op = vec2<f32>(gid.xy);
    if (op.x >= p.out_size.x || op.y >= p.out_size.y) { return; }

    let scale = p.in_size / p.out_size;
    var pp = (op + vec2<f32>(0.5, 0.5)) * scale - vec2<f32>(0.5, 0.5);
    let fp = floor(pp);
    pp = pp - fp;
    let f0 = vec2<i32>(fp);

    //    b c
    //  e f g h
    //  i j k l
    //    n o
    let b = tap(f0 + vec2<i32>(0, -1));
    let c = tap(f0 + vec2<i32>(1, -1));
    let e = tap(f0 + vec2<i32>(-1, 0));
    let f = tap(f0 + vec2<i32>(0, 0));
    let g = tap(f0 + vec2<i32>(1, 0));
    let h = tap(f0 + vec2<i32>(2, 0));
    let i = tap(f0 + vec2<i32>(-1, 1));
    let j = tap(f0 + vec2<i32>(0, 1));
    let k = tap(f0 + vec2<i32>(1, 1));
    let l = tap(f0 + vec2<i32>(2, 1));
    let n = tap(f0 + vec2<i32>(0, 2));
    let o = tap(f0 + vec2<i32>(1, 2));

    let bl = luma(b); let cl = luma(c); let el = luma(e); let fl = luma(f);
    let gl = luma(g); let hl = luma(h); let il = luma(i); let jl = luma(j);
    let kl = luma(k); let ll = luma(l); let nl = luma(n); let ol = luma(o);

    var acc3 = vec3<f32>(0.0);
    acc3 = easu_set((1.0 - pp.x) * (1.0 - pp.y), bl, el, fl, gl, jl, acc3.xy, acc3.z);
    acc3 = easu_set(pp.x * (1.0 - pp.y), cl, fl, gl, hl, kl, acc3.xy, acc3.z);
    acc3 = easu_set((1.0 - pp.x) * pp.y, fl, il, jl, kl, nl, acc3.xy, acc3.z);
    acc3 = easu_set(pp.x * pp.y, gl, jl, kl, ll, ol, acc3.xy, acc3.z);

    var dir = acc3.xy;
    var len = acc3.z;
    let dir2 = dir * dir;
    var dir_r = dir2.x + dir2.y;
    let zro = dir_r < (1.0 / 32768.0);
    dir_r = inverseSqrt(max(dir_r, 1.0e-12));
    if (zro) {
        dir_r = 1.0;
        dir.x = 1.0;
    }
    dir = dir * dir_r;
    len = len * 0.5;
    len = len * len;
    let stretch = (dir.x * dir.x + dir.y * dir.y) / max(abs(dir.x), abs(dir.y));
    let len2 = vec2<f32>(1.0 + (stretch - 1.0) * len, 1.0 - 0.5 * len);
    let lob = 0.5 + ((1.0 / 4.0 - 0.04) - 0.5) * len;
    let clp = 1.0 / lob;

    var acc = Acc(vec3<f32>(0.0), 0.0);
    acc = easu_tap(acc, vec2<f32>(0.0, -1.0) - pp, dir, len2, lob, clp, b);
    acc = easu_tap(acc, vec2<f32>(1.0, -1.0) - pp, dir, len2, lob, clp, c);
    acc = easu_tap(acc, vec2<f32>(-1.0, 1.0) - pp, dir, len2, lob, clp, i);
    acc = easu_tap(acc, vec2<f32>(0.0, 1.0) - pp, dir, len2, lob, clp, j);
    acc = easu_tap(acc, vec2<f32>(0.0, 0.0) - pp, dir, len2, lob, clp, f);
    acc = easu_tap(acc, vec2<f32>(-1.0, 0.0) - pp, dir, len2, lob, clp, e);
    acc = easu_tap(acc, vec2<f32>(1.0, 1.0) - pp, dir, len2, lob, clp, k);
    acc = easu_tap(acc, vec2<f32>(2.0, 1.0) - pp, dir, len2, lob, clp, l);
    acc = easu_tap(acc, vec2<f32>(2.0, 0.0) - pp, dir, len2, lob, clp, h);
    acc = easu_tap(acc, vec2<f32>(1.0, 0.0) - pp, dir, len2, lob, clp, g);
    acc = easu_tap(acc, vec2<f32>(1.0, 2.0) - pp, dir, len2, lob, clp, o);
    acc = easu_tap(acc, vec2<f32>(0.0, 2.0) - pp, dir, len2, lob, clp, n);

    // Deringing: clamp to the local 2x2 neighbourhood.
    let mn = min(min(f, g), min(j, k));
    let mx = max(max(f, g), max(j, k));
    let pix = min(mx, max(mn, acc.c / acc.w));
    textureStore(dst, vec2<i32>(gid.xy), vec4<f32>(pix, 1.0));
}
