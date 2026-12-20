// NVIDIA Image Scaling (NIS) v1.0.3 scaler, for FreeFrame.
//
// Generated from NIS_Main.glsl and NIS_Scaler.h of the NVIDIA Image Scaling SDK
// (https://github.com/NVIDIAGameWorks/NVIDIAImageScaling) with glslang and naga:
//   defines NIS_SCALER=1 NIS_USE_HALF_PRECISION=0 NIS_HDR_MODE=0
//           NIS_BLOCK_WIDTH=32 NIS_BLOCK_HEIGHT=24 NIS_THREAD_GROUP_SIZE=128
//   (out_texture declared rgba8; 16-bit extensions removed). See tools/gen-nis.sh.
// Copyright (c) 2022 NVIDIA CORPORATION & AFFILIATES. All rights reserved.
// Licensed under the MIT License; see THIRD_PARTY_LICENSES.md.
// Do not edit by hand.

struct const_buffer {
    kDetectRatio: f32,
    kDetectThres: f32,
    kMinContrastRatio: f32,
    kRatioNorm: f32,
    kContrastBoost: f32,
    kEps: f32,
    kSharpStartY: f32,
    kSharpScaleY: f32,
    kSharpStrengthMin: f32,
    kSharpStrengthScale: f32,
    kSharpLimitMin: f32,
    kSharpLimitScale: f32,
    kScaleX: f32,
    kScaleY: f32,
    kDstNormX: f32,
    kDstNormY: f32,
    kSrcNormX: f32,
    kSrcNormY: f32,
    kInputViewportOriginX: u32,
    kInputViewportOriginY: u32,
    kInputViewportWidth: u32,
    kInputViewportHeight: u32,
    kOutputViewportOriginX: u32,
    kOutputViewportOriginY: u32,
    kOutputViewportWidth: u32,
    kOutputViewportHeight: u32,
    reserved0_: f32,
    reserved1_: f32,
}

@group(0) @binding(0)
var<uniform> unnamed: const_buffer;
@group(0) @binding(4)
var coef_scaler: texture_2d<f32>;
@group(0) @binding(1)
var samplerLinearClamp: sampler;
var<workgroup> shCoefScaler: array<array<f32, 6>, 64>;
@group(0) @binding(5)
var coef_usm: texture_2d<f32>;
var<workgroup> shCoefUSM: array<array<f32, 6>, 64>;
@group(0) @binding(2)
var in_texture: texture_2d<f32>;
var<workgroup> shPixelsY: array<f32, 1140>;
var<workgroup> shEdgeMap: array<vec4<f32>, 884>;
@group(0) @binding(3)
var out_texture: texture_storage_2d<rgba8unorm,write>;
var<private> gl_WorkGroupID_1: vec3<u32>;
var<private> gl_LocalInvocationID_1: vec3<u32>;

fn CalcLTI_u0028_f1_u003b_f1_u003b_f1_u003b_f1_u003b_f1_u003b_f1_u003b_i1_u003b(p0_: ptr<function, f32>, p1_: ptr<function, f32>, p2_: ptr<function, f32>, p3_: ptr<function, f32>, p4_: ptr<function, f32>, p5_: ptr<function, f32>, phase_index: ptr<function, i32>) -> f32 {
    var selector: bool;
    var sel: f32;
    var a_min: f32;
    var a_max: f32;
    var b_min: f32;
    var b_max: f32;
    var a_cont: f32;
    var b_cont: f32;
    var cont_ratio: f32;

    let _e77 = (*phase_index);
    selector = (_e77 <= 32i);
    let _e79 = selector;
    let _e80 = (*p0_);
    let _e81 = (*p3_);
    sel = select(_e81, _e80, _e79);
    let _e83 = (*p1_);
    let _e84 = (*p2_);
    let _e86 = sel;
    a_min = min(min(_e83, _e84), _e86);
    let _e88 = (*p1_);
    let _e89 = (*p2_);
    let _e91 = sel;
    a_max = max(max(_e88, _e89), _e91);
    let _e93 = selector;
    let _e94 = (*p2_);
    let _e95 = (*p5_);
    sel = select(_e95, _e94, _e93);
    let _e97 = (*p3_);
    let _e98 = (*p4_);
    let _e100 = sel;
    b_min = min(min(_e97, _e98), _e100);
    let _e102 = (*p3_);
    let _e103 = (*p4_);
    let _e105 = sel;
    b_max = max(max(_e102, _e103), _e105);
    let _e107 = a_max;
    let _e108 = a_min;
    a_cont = (_e107 - _e108);
    let _e110 = b_max;
    let _e111 = b_min;
    b_cont = (_e110 - _e111);
    let _e113 = a_cont;
    let _e114 = b_cont;
    let _e116 = a_cont;
    let _e117 = b_cont;
    let _e120 = unnamed.kEps;
    cont_ratio = (max(_e113, _e114) / (min(_e116, _e117) + _e120));
    let _e123 = cont_ratio;
    let _e125 = unnamed.kMinContrastRatio;
    let _e128 = unnamed.kRatioNorm;
    let _e133 = unnamed.kContrastBoost;
    return ((1f - clamp(((_e123 - _e125) * _e128), 0f, 1f)) * _e133);
}

fn EvalPoly6_u0028_f1_u005b_6_u005d_u003b_i1_u003b(pxl: array<f32, 6>, phase_int: ptr<function, i32>) -> f32 {
    var y: f32;
    var i: i32;
    var indexable: array<f32, 6>;
    var y_usm: f32;
    var i_1: i32;
    var indexable_1: array<f32, 6>;
    var y_scale: f32;
    var y_sharpness: f32;
    var y_sharpness_limit: f32;
    var param: f32;
    var param_1: f32;
    var param_2: f32;
    var param_3: f32;
    var param_4: f32;
    var param_5: f32;
    var param_6: i32;

    y = 0f;
    i = 0i;
    loop {
        let _e79 = i;
        if (_e79 < 6i) {
            let _e81 = (*phase_int);
            let _e82 = i;
            let _e85 = shCoefScaler[_e81][_e82];
            let _e86 = i;
            indexable = pxl;
            let _e88 = indexable[_e86];
            let _e90 = y;
            y = (_e90 + (_e85 * _e88));
            continue;
        } else {
            break;
        }
        continuing {
            let _e92 = i;
            i = (_e92 + 1i);
        }
    }
    y_usm = 0f;
    i_1 = 0i;
    loop {
        let _e94 = i_1;
        if (_e94 < 6i) {
            let _e96 = (*phase_int);
            let _e97 = i_1;
            let _e100 = shCoefUSM[_e96][_e97];
            let _e101 = i_1;
            indexable_1 = pxl;
            let _e103 = indexable_1[_e101];
            let _e105 = y_usm;
            y_usm = (_e105 + (_e100 * _e103));
            continue;
        } else {
            break;
        }
        continuing {
            let _e107 = i_1;
            i_1 = (_e107 + 1i);
        }
    }
    let _e109 = y;
    let _e112 = unnamed.kSharpStartY;
    let _e115 = unnamed.kSharpScaleY;
    y_scale = (1f - clamp((((_e109 * 1f) - _e112) * _e115), 0f, 1f));
    let _e119 = y_scale;
    let _e121 = unnamed.kSharpStrengthScale;
    let _e124 = unnamed.kSharpStrengthMin;
    y_sharpness = ((_e119 * _e121) + _e124);
    let _e126 = y_sharpness;
    let _e127 = y_usm;
    y_usm = (_e127 * _e126);
    let _e129 = y_scale;
    let _e131 = unnamed.kSharpLimitScale;
    let _e134 = unnamed.kSharpLimitMin;
    let _e136 = y;
    y_sharpness_limit = (((_e129 * _e131) + _e134) * _e136);
    let _e138 = y_sharpness_limit;
    let _e139 = y_sharpness_limit;
    let _e141 = y_usm;
    y_usm = min(_e138, max(-(_e139), _e141));
    param = pxl[0];
    param_1 = pxl[1];
    param_2 = pxl[2];
    param_3 = pxl[3];
    param_4 = pxl[4];
    param_5 = pxl[5];
    let _e150 = (*phase_int);
    param_6 = _e150;
    let _e151 = CalcLTI_u0028_f1_u003b_f1_u003b_f1_u003b_f1_u003b_f1_u003b_f1_u003b_i1_u003b((&param), (&param_1), (&param_2), (&param_3), (&param_4), (&param_5), (&param_6));
    let _e152 = y_usm;
    y_usm = (_e152 * _e151);
    let _e154 = y;
    let _e155 = y_usm;
    return (_e154 + _e155);
}

fn AddDirFilters_u0028_f1_u005b_6_u005d_u005b_6_u005d_u003b_f1_u003b_f1_u003b_i1_u003b_i1_u003b_vf4_u003b(p: ptr<function, array<array<f32, 6>, 6>>, phase_x_frac: ptr<function, f32>, phase_y_frac: ptr<function, f32>, phase_x_frac_int: ptr<function, i32>, phase_y_frac_int: ptr<function, i32>, w: ptr<function, vec4<f32>>) -> f32 {
    var f: f32;
    var i_2: i32;
    var interp0Deg: array<f32, 6>;
    var param_7: i32;
    var i_3: i32;
    var interp90Deg: array<f32, 6>;
    var param_8: i32;
    var pphase_b45_: f32;
    var temp_interp45Deg: array<f32, 7>;
    var a: f32;
    var local: f32;
    var b: f32;
    var local_1: f32;
    var c: f32;
    var local_2: f32;
    var d: f32;
    var local_3: f32;
    var pphase_p45_: f32;
    var i_4: i32;
    var interp45Deg: array<f32, 6>;
    var i_5: i32;
    var param_9: i32;
    var pphase_b135_: f32;
    var temp_interp135Deg: array<f32, 7>;
    var a_1: f32;
    var local_4: f32;
    var b_1: f32;
    var local_5: f32;
    var c_1: f32;
    var local_6: f32;
    var d_1: f32;
    var local_7: f32;
    var pphase_p135_: f32;
    var i_6: i32;
    var interp135Deg: array<f32, 6>;
    var i_7: i32;
    var param_10: i32;

    f = 0f;
    let _e105 = (*w)[0u];
    if (_e105 > 0f) {
        i_2 = 0i;
        loop {
            let _e107 = i_2;
            if (_e107 < 6i) {
                let _e109 = i_2;
                let _e110 = i_2;
                let _e113 = (*p)[_e110][2i];
                let _e114 = i_2;
                let _e117 = (*p)[_e114][3i];
                let _e118 = (*phase_x_frac);
                interp0Deg[_e109] = mix(_e113, _e117, _e118);
                continue;
            } else {
                break;
            }
            continuing {
                let _e121 = i_2;
                i_2 = (_e121 + 1i);
            }
        }
        let _e123 = interp0Deg;
        let _e124 = (*phase_y_frac_int);
        param_7 = _e124;
        let _e125 = EvalPoly6_u0028_f1_u005b_6_u005d_u003b_i1_u003b(_e123, (&param_7));
        let _e127 = (*w)[0u];
        let _e129 = f;
        f = (_e129 + (_e125 * _e127));
    }
    let _e132 = (*w)[1u];
    if (_e132 > 0f) {
        i_3 = 0i;
        loop {
            let _e134 = i_3;
            if (_e134 < 6i) {
                let _e136 = i_3;
                let _e137 = i_3;
                let _e140 = (*p)[2i][_e137];
                let _e141 = i_3;
                let _e144 = (*p)[3i][_e141];
                let _e145 = (*phase_y_frac);
                interp90Deg[_e136] = mix(_e140, _e144, _e145);
                continue;
            } else {
                break;
            }
            continuing {
                let _e148 = i_3;
                i_3 = (_e148 + 1i);
            }
        }
        let _e150 = interp90Deg;
        let _e151 = (*phase_x_frac_int);
        param_8 = _e151;
        let _e152 = EvalPoly6_u0028_f1_u005b_6_u005d_u003b_i1_u003b(_e150, (&param_8));
        let _e154 = (*w)[1u];
        let _e156 = f;
        f = (_e156 + (_e152 * _e154));
    }
    let _e159 = (*w)[2u];
    if (_e159 > 0f) {
        let _e161 = (*phase_x_frac);
        let _e162 = (*phase_y_frac);
        pphase_b45_ = (0.5f + (0.5f * (_e161 - _e162)));
        let _e168 = (*p)[2i][1i];
        let _e171 = (*p)[1i][2i];
        let _e172 = pphase_b45_;
        temp_interp45Deg[1i] = mix(_e168, _e171, _e172);
        let _e177 = (*p)[3i][2i];
        let _e180 = (*p)[2i][3i];
        let _e181 = pphase_b45_;
        temp_interp45Deg[3i] = mix(_e177, _e180, _e181);
        let _e186 = (*p)[4i][3i];
        let _e189 = (*p)[3i][4i];
        let _e190 = pphase_b45_;
        temp_interp45Deg[5i] = mix(_e186, _e189, _e190);
        let _e193 = pphase_b45_;
        pphase_b45_ = (_e193 - 0.5f);
        let _e195 = pphase_b45_;
        if (_e195 >= 0f) {
            let _e199 = (*p)[0i][2i];
            local = _e199;
        } else {
            let _e202 = (*p)[2i][0i];
            local = _e202;
        }
        let _e203 = local;
        a = _e203;
        let _e204 = pphase_b45_;
        if (_e204 >= 0f) {
            let _e208 = (*p)[1i][3i];
            local_1 = _e208;
        } else {
            let _e211 = (*p)[3i][1i];
            local_1 = _e211;
        }
        let _e212 = local_1;
        b = _e212;
        let _e213 = pphase_b45_;
        if (_e213 >= 0f) {
            let _e217 = (*p)[2i][4i];
            local_2 = _e217;
        } else {
            let _e220 = (*p)[4i][2i];
            local_2 = _e220;
        }
        let _e221 = local_2;
        c = _e221;
        let _e222 = pphase_b45_;
        if (_e222 >= 0f) {
            let _e226 = (*p)[3i][5i];
            local_3 = _e226;
        } else {
            let _e229 = (*p)[5i][3i];
            local_3 = _e229;
        }
        let _e230 = local_3;
        d = _e230;
        let _e233 = (*p)[1i][1i];
        let _e234 = a;
        let _e235 = pphase_b45_;
        temp_interp45Deg[0i] = mix(_e233, _e234, abs(_e235));
        let _e241 = (*p)[2i][2i];
        let _e242 = b;
        let _e243 = pphase_b45_;
        temp_interp45Deg[2i] = mix(_e241, _e242, abs(_e243));
        let _e249 = (*p)[3i][3i];
        let _e250 = c;
        let _e251 = pphase_b45_;
        temp_interp45Deg[4i] = mix(_e249, _e250, abs(_e251));
        let _e257 = (*p)[4i][4i];
        let _e258 = d;
        let _e259 = pphase_b45_;
        temp_interp45Deg[6i] = mix(_e257, _e258, abs(_e259));
        let _e263 = (*phase_x_frac);
        let _e264 = (*phase_y_frac);
        pphase_p45_ = (_e263 + _e264);
        let _e266 = pphase_p45_;
        if (_e266 >= 1f) {
            i_4 = 0i;
            loop {
                let _e268 = i_4;
                if (_e268 < 6i) {
                    let _e270 = i_4;
                    let _e271 = i_4;
                    let _e274 = temp_interp45Deg[(_e271 + 1i)];
                    interp45Deg[_e270] = _e274;
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e276 = i_4;
                    i_4 = (_e276 + 1i);
                }
            }
            let _e278 = pphase_p45_;
            pphase_p45_ = (_e278 - 1f);
        } else {
            i_5 = 0i;
            loop {
                let _e280 = i_5;
                if (_e280 < 6i) {
                    let _e282 = i_5;
                    let _e283 = i_5;
                    let _e285 = temp_interp45Deg[_e283];
                    interp45Deg[_e282] = _e285;
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e287 = i_5;
                    i_5 = (_e287 + 1i);
                }
            }
        }
        let _e289 = interp45Deg;
        let _e290 = pphase_p45_;
        param_9 = i32((_e290 * 64f));
        let _e293 = EvalPoly6_u0028_f1_u005b_6_u005d_u003b_i1_u003b(_e289, (&param_9));
        let _e295 = (*w)[2u];
        let _e297 = f;
        f = (_e297 + (_e293 * _e295));
    }
    let _e300 = (*w)[3u];
    if (_e300 > 0f) {
        let _e302 = (*phase_x_frac);
        let _e303 = (*phase_y_frac);
        pphase_b135_ = (0.5f * (_e302 + _e303));
        let _e308 = (*p)[3i][1i];
        let _e311 = (*p)[4i][2i];
        let _e312 = pphase_b135_;
        temp_interp135Deg[1i] = mix(_e308, _e311, _e312);
        let _e317 = (*p)[2i][2i];
        let _e320 = (*p)[3i][3i];
        let _e321 = pphase_b135_;
        temp_interp135Deg[3i] = mix(_e317, _e320, _e321);
        let _e326 = (*p)[1i][3i];
        let _e329 = (*p)[2i][4i];
        let _e330 = pphase_b135_;
        temp_interp135Deg[5i] = mix(_e326, _e329, _e330);
        let _e333 = pphase_b135_;
        pphase_b135_ = (_e333 - 0.5f);
        let _e335 = pphase_b135_;
        if (_e335 >= 0f) {
            let _e339 = (*p)[5i][2i];
            local_4 = _e339;
        } else {
            let _e342 = (*p)[3i][0i];
            local_4 = _e342;
        }
        let _e343 = local_4;
        a_1 = _e343;
        let _e344 = pphase_b135_;
        if (_e344 >= 0f) {
            let _e348 = (*p)[4i][3i];
            local_5 = _e348;
        } else {
            let _e351 = (*p)[2i][1i];
            local_5 = _e351;
        }
        let _e352 = local_5;
        b_1 = _e352;
        let _e353 = pphase_b135_;
        if (_e353 >= 0f) {
            let _e357 = (*p)[3i][4i];
            local_6 = _e357;
        } else {
            let _e360 = (*p)[1i][2i];
            local_6 = _e360;
        }
        let _e361 = local_6;
        c_1 = _e361;
        let _e362 = pphase_b135_;
        if (_e362 >= 0f) {
            let _e366 = (*p)[2i][5i];
            local_7 = _e366;
        } else {
            let _e369 = (*p)[0i][3i];
            local_7 = _e369;
        }
        let _e370 = local_7;
        d_1 = _e370;
        let _e373 = (*p)[4i][1i];
        let _e374 = a_1;
        let _e375 = pphase_b135_;
        temp_interp135Deg[0i] = mix(_e373, _e374, abs(_e375));
        let _e381 = (*p)[3i][2i];
        let _e382 = b_1;
        let _e383 = pphase_b135_;
        temp_interp135Deg[2i] = mix(_e381, _e382, abs(_e383));
        let _e389 = (*p)[2i][3i];
        let _e390 = c_1;
        let _e391 = pphase_b135_;
        temp_interp135Deg[4i] = mix(_e389, _e390, abs(_e391));
        let _e397 = (*p)[1i][4i];
        let _e398 = d_1;
        let _e399 = pphase_b135_;
        temp_interp135Deg[6i] = mix(_e397, _e398, abs(_e399));
        let _e403 = (*phase_x_frac);
        let _e404 = (*phase_y_frac);
        pphase_p135_ = (1f + (_e403 - _e404));
        let _e407 = pphase_p135_;
        if (_e407 >= 1f) {
            i_6 = 0i;
            loop {
                let _e409 = i_6;
                if (_e409 < 6i) {
                    let _e411 = i_6;
                    let _e412 = i_6;
                    let _e415 = temp_interp135Deg[(_e412 + 1i)];
                    interp135Deg[_e411] = _e415;
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e417 = i_6;
                    i_6 = (_e417 + 1i);
                }
            }
            let _e419 = pphase_p135_;
            pphase_p135_ = (_e419 - 1f);
        } else {
            i_7 = 0i;
            loop {
                let _e421 = i_7;
                if (_e421 < 6i) {
                    let _e423 = i_7;
                    let _e424 = i_7;
                    let _e426 = temp_interp135Deg[_e424];
                    interp135Deg[_e423] = _e426;
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e428 = i_7;
                    i_7 = (_e428 + 1i);
                }
            }
        }
        let _e430 = interp135Deg;
        let _e431 = pphase_p135_;
        param_10 = i32((_e431 * 64f));
        let _e434 = EvalPoly6_u0028_f1_u005b_6_u005d_u003b_i1_u003b(_e430, (&param_10));
        let _e436 = (*w)[3u];
        let _e438 = f;
        f = (_e438 + (_e434 * _e436));
    }
    let _e440 = f;
    return _e440;
}

fn FilterNormal_u0028_f1_u005b_6_u005d_u005b_6_u005d_u003b_i1_u003b_i1_u003b(p_1: array<array<f32, 6>, 6>, phase_x_frac_int_1: ptr<function, i32>, phase_y_frac_int_1: ptr<function, i32>) -> f32 {
    var h_acc: f32;
    var j: i32;
    var v_acc: f32;
    var i_8: i32;
    var indexable_2: array<array<f32, 6>, 6>;

    h_acc = 0f;
    j = 0i;
    loop {
        let _e69 = j;
        if (_e69 < 6i) {
            v_acc = 0f;
            i_8 = 0i;
            loop {
                let _e71 = i_8;
                if (_e71 < 6i) {
                    let _e73 = i_8;
                    let _e74 = j;
                    indexable_2 = p_1;
                    let _e77 = indexable_2[_e73][_e74];
                    let _e78 = (*phase_y_frac_int_1);
                    let _e79 = i_8;
                    let _e82 = shCoefScaler[_e78][_e79];
                    let _e84 = v_acc;
                    v_acc = (_e84 + (_e77 * _e82));
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e86 = i_8;
                    i_8 = (_e86 + 1i);
                }
            }
            let _e88 = v_acc;
            let _e89 = (*phase_x_frac_int_1);
            let _e90 = j;
            let _e93 = shCoefScaler[_e89][_e90];
            let _e95 = h_acc;
            h_acc = (_e95 + (_e88 * _e93));
            continue;
        } else {
            break;
        }
        continuing {
            let _e97 = j;
            j = (_e97 + 1i);
        }
    }
    let _e99 = h_acc;
    return _e99;
}

fn GetInterpEdgeMap_u0028_vf4_u005b_2_u005d_u005b_2_u005d_u003b_f1_u003b_f1_u003b(edge: array<array<vec4<f32>, 2>, 2>, phase_frac_x: ptr<function, f32>, phase_frac_y: ptr<function, f32>) -> vec4<f32> {
    var h0_: vec4<f32>;
    var h1_: vec4<f32>;

    let _e70 = (*phase_frac_x);
    h0_ = mix(edge[0][0], edge[0][1], vec4(_e70));
    let _e77 = (*phase_frac_x);
    h1_ = mix(edge[1][0], edge[1][1], vec4(_e77));
    let _e80 = h0_;
    let _e81 = h1_;
    let _e82 = (*phase_frac_y);
    return mix(_e80, _e81, vec4(_e82));
}

fn LoadFilterBanksSh_u0028_i1_u003b(i0_: ptr<function, i32>) {
    var i_9: i32;
    var phase: i32;
    var vIdx: i32;
    var v: vec4<f32>;
    var filterOffset: i32;

    let _e67 = (*i0_);
    i_9 = _e67;
    let _e68 = i_9;
    if (_e68 < 128i) {
        let _e70 = i_9;
        phase = (_e70 >> u32(1i));
        let _e73 = i_9;
        vIdx = (_e73 & 1i);
        let _e75 = vIdx;
        let _e76 = phase;
        let _e78 = textureLoad(coef_scaler, vec2<i32>(_e75, _e76), 0i);
        v = _e78;
        let _e79 = vIdx;
        filterOffset = (_e79 * 4i);
        let _e81 = phase;
        let _e82 = filterOffset;
        let _e85 = v[0u];
        shCoefScaler[_e81][(_e82 + 0i)] = _e85;
        let _e88 = phase;
        let _e89 = filterOffset;
        let _e92 = v[1u];
        shCoefScaler[_e88][(_e89 + 1i)] = _e92;
        let _e95 = vIdx;
        if (_e95 == 0i) {
            let _e97 = phase;
            let _e99 = v[2u];
            shCoefScaler[_e97][2i] = _e99;
            let _e102 = phase;
            let _e104 = v[3u];
            shCoefScaler[_e102][3i] = _e104;
        }
        let _e107 = vIdx;
        let _e108 = phase;
        let _e110 = textureLoad(coef_usm, vec2<i32>(_e107, _e108), 0i);
        v = _e110;
        let _e111 = phase;
        let _e112 = filterOffset;
        let _e115 = v[0u];
        shCoefUSM[_e111][(_e112 + 0i)] = _e115;
        let _e118 = phase;
        let _e119 = filterOffset;
        let _e122 = v[1u];
        shCoefUSM[_e118][(_e119 + 1i)] = _e122;
        let _e125 = vIdx;
        if (_e125 == 0i) {
            let _e127 = phase;
            let _e129 = v[2u];
            shCoefUSM[_e127][2i] = _e129;
            let _e132 = phase;
            let _e134 = v[3u];
            shCoefUSM[_e132][3i] = _e134;
        }
    }
    return;
}

fn GetEdgeMap_u0028_f1_u005b_4_u005d_u005b_4_u005d_u003b_i1_u003b_i1_u003b(p_2: ptr<function, array<array<f32, 4>, 4>>, i_10: ptr<function, i32>, j_1: ptr<function, i32>) -> vec4<f32> {
    var g_0_: f32;
    var g_45_: f32;
    var g_90_: f32;
    var g_135_: f32;
    var g_0_90_max: f32;
    var g_0_90_min: f32;
    var g_45_135_max: f32;
    var g_45_135_min: f32;
    var e_0_90_: f32;
    var e_45_135_: f32;
    var c_0_90_: bool;
    var c_45_135_: bool;
    var c_g_0_90_: bool;
    var c_g_45_135_: bool;
    var f_e_0_90_: f32;
    var f_e_45_135_: f32;
    var weight_0_: f32;
    var weight_90_: f32;
    var weight_45_: f32;
    var weight_135_: f32;
    var phi_332_: bool;
    var phi_350_: bool;

    let _e84 = (*i_10);
    let _e86 = (*j_1);
    let _e90 = (*p_2)[(0i + _e84)][(0i + _e86)];
    let _e91 = (*i_10);
    let _e93 = (*j_1);
    let _e97 = (*p_2)[(0i + _e91)][(1i + _e93)];
    let _e99 = (*i_10);
    let _e101 = (*j_1);
    let _e105 = (*p_2)[(0i + _e99)][(2i + _e101)];
    let _e107 = (*i_10);
    let _e109 = (*j_1);
    let _e113 = (*p_2)[(2i + _e107)][(0i + _e109)];
    let _e115 = (*i_10);
    let _e117 = (*j_1);
    let _e121 = (*p_2)[(2i + _e115)][(1i + _e117)];
    let _e123 = (*i_10);
    let _e125 = (*j_1);
    let _e129 = (*p_2)[(2i + _e123)][(2i + _e125)];
    g_0_ = abs((((((_e90 + _e97) + _e105) - _e113) - _e121) - _e129));
    let _e132 = (*i_10);
    let _e134 = (*j_1);
    let _e138 = (*p_2)[(1i + _e132)][(0i + _e134)];
    let _e139 = (*i_10);
    let _e141 = (*j_1);
    let _e145 = (*p_2)[(0i + _e139)][(0i + _e141)];
    let _e147 = (*i_10);
    let _e149 = (*j_1);
    let _e153 = (*p_2)[(0i + _e147)][(1i + _e149)];
    let _e155 = (*i_10);
    let _e157 = (*j_1);
    let _e161 = (*p_2)[(2i + _e155)][(1i + _e157)];
    let _e163 = (*i_10);
    let _e165 = (*j_1);
    let _e169 = (*p_2)[(2i + _e163)][(2i + _e165)];
    let _e171 = (*i_10);
    let _e173 = (*j_1);
    let _e177 = (*p_2)[(1i + _e171)][(2i + _e173)];
    g_45_ = abs((((((_e138 + _e145) + _e153) - _e161) - _e169) - _e177));
    let _e180 = (*i_10);
    let _e182 = (*j_1);
    let _e186 = (*p_2)[(0i + _e180)][(0i + _e182)];
    let _e187 = (*i_10);
    let _e189 = (*j_1);
    let _e193 = (*p_2)[(1i + _e187)][(0i + _e189)];
    let _e195 = (*i_10);
    let _e197 = (*j_1);
    let _e201 = (*p_2)[(2i + _e195)][(0i + _e197)];
    let _e203 = (*i_10);
    let _e205 = (*j_1);
    let _e209 = (*p_2)[(0i + _e203)][(2i + _e205)];
    let _e211 = (*i_10);
    let _e213 = (*j_1);
    let _e217 = (*p_2)[(1i + _e211)][(2i + _e213)];
    let _e219 = (*i_10);
    let _e221 = (*j_1);
    let _e225 = (*p_2)[(2i + _e219)][(2i + _e221)];
    g_90_ = abs((((((_e186 + _e193) + _e201) - _e209) - _e217) - _e225));
    let _e228 = (*i_10);
    let _e230 = (*j_1);
    let _e234 = (*p_2)[(1i + _e228)][(0i + _e230)];
    let _e235 = (*i_10);
    let _e237 = (*j_1);
    let _e241 = (*p_2)[(2i + _e235)][(0i + _e237)];
    let _e243 = (*i_10);
    let _e245 = (*j_1);
    let _e249 = (*p_2)[(2i + _e243)][(1i + _e245)];
    let _e251 = (*i_10);
    let _e253 = (*j_1);
    let _e257 = (*p_2)[(0i + _e251)][(1i + _e253)];
    let _e259 = (*i_10);
    let _e261 = (*j_1);
    let _e265 = (*p_2)[(0i + _e259)][(2i + _e261)];
    let _e267 = (*i_10);
    let _e269 = (*j_1);
    let _e273 = (*p_2)[(1i + _e267)][(2i + _e269)];
    g_135_ = abs((((((_e234 + _e241) + _e249) - _e257) - _e265) - _e273));
    let _e276 = g_0_;
    let _e277 = g_90_;
    g_0_90_max = max(_e276, _e277);
    let _e279 = g_0_;
    let _e280 = g_90_;
    g_0_90_min = min(_e279, _e280);
    let _e282 = g_45_;
    let _e283 = g_135_;
    g_45_135_max = max(_e282, _e283);
    let _e285 = g_45_;
    let _e286 = g_135_;
    g_45_135_min = min(_e285, _e286);
    e_0_90_ = 0f;
    e_45_135_ = 0f;
    let _e288 = g_0_90_max;
    let _e289 = g_45_135_max;
    if ((_e288 + _e289) == 0f) {
        return vec4<f32>(0f, 0f, 0f, 0f);
    }
    let _e292 = g_0_90_max;
    let _e293 = g_0_90_max;
    let _e294 = g_45_135_max;
    e_0_90_ = min((_e292 / (_e293 + _e294)), 1f);
    let _e298 = e_0_90_;
    e_45_135_ = (1f - _e298);
    let _e300 = g_0_90_max;
    let _e301 = g_0_90_min;
    let _e303 = unnamed.kDetectRatio;
    let _e305 = (_e300 > (_e301 * _e303));
    phi_332_ = _e305;
    if _e305 {
        let _e306 = g_0_90_max;
        let _e308 = unnamed.kDetectThres;
        phi_332_ = (_e306 > _e308);
    }
    let _e311 = phi_332_;
    let _e312 = g_0_90_max;
    let _e313 = g_45_135_min;
    c_0_90_ = (_e311 && (_e312 > _e313));
    let _e316 = g_45_135_max;
    let _e317 = g_45_135_min;
    let _e319 = unnamed.kDetectRatio;
    let _e321 = (_e316 > (_e317 * _e319));
    phi_350_ = _e321;
    if _e321 {
        let _e322 = g_45_135_max;
        let _e324 = unnamed.kDetectThres;
        phi_350_ = (_e322 > _e324);
    }
    let _e327 = phi_350_;
    let _e328 = g_45_135_max;
    let _e329 = g_0_90_min;
    c_45_135_ = (_e327 && (_e328 > _e329));
    let _e332 = g_0_90_max;
    let _e333 = g_0_;
    c_g_0_90_ = (_e332 == _e333);
    let _e335 = g_45_135_max;
    let _e336 = g_45_;
    c_g_45_135_ = (_e335 == _e336);
    let _e338 = c_0_90_;
    let _e339 = c_45_135_;
    let _e341 = e_0_90_;
    f_e_0_90_ = select(1f, _e341, (_e338 && _e339));
    let _e343 = c_0_90_;
    let _e344 = c_45_135_;
    let _e346 = e_45_135_;
    f_e_45_135_ = select(1f, _e346, (_e343 && _e344));
    let _e348 = c_0_90_;
    let _e349 = c_g_0_90_;
    let _e351 = f_e_0_90_;
    weight_0_ = select(0f, _e351, (_e348 && _e349));
    let _e353 = c_0_90_;
    let _e354 = c_g_0_90_;
    let _e357 = f_e_0_90_;
    weight_90_ = select(0f, _e357, (_e353 && !(_e354)));
    let _e359 = c_45_135_;
    let _e360 = c_g_45_135_;
    let _e362 = f_e_45_135_;
    weight_45_ = select(0f, _e362, (_e359 && _e360));
    let _e364 = c_45_135_;
    let _e365 = c_g_45_135_;
    let _e368 = f_e_45_135_;
    weight_135_ = select(0f, _e368, (_e364 && !(_e365)));
    let _e370 = weight_0_;
    let _e371 = weight_90_;
    let _e372 = weight_45_;
    let _e373 = weight_135_;
    return vec4<f32>(_e370, _e371, _e372, _e373);
}

fn getY_u0028_vf3_u003b(rgba: ptr<function, vec3<f32>>) -> f32 {
    let _e63 = (*rgba)[0u];
    let _e66 = (*rgba)[1u];
    let _e70 = (*rgba)[2u];
    return (((0.2126f * _e63) + (0.7152f * _e66)) + (0.0722f * _e70));
}

fn NVScaler_u0028_vu2_u003b_u1_u003b(blockIdx: ptr<function, vec2<u32>>, threadIdx: ptr<function, u32>) {
    var dstBlockX: i32;
    var dstBlockY: i32;
    var srcBlockStartX: i32;
    var srcBlockStartY: i32;
    var srcBlockEndX: i32;
    var srcBlockEndY: i32;
    var numTilePixelsX: i32;
    var numTilePixelsY: i32;
    var numTilePixels: i32;
    var numEdgeMapPixelsX: i32;
    var numEdgeMapPixelsY: i32;
    var numEdgeMapPixels: i32;
    var i_11: u32;
    var py: u32;
    var px: u32;
    var kShift: f32;
    var tx: f32;
    var ty: f32;
    var j_2: i32;
    var k: i32;
    var px_1: vec4<f32>;
    var p_3: array<array<f32, 2>, 2>;
    var param_11: vec3<f32>;
    var idx: u32;
    var i_12: u32;
    var py_1: u32;
    var px_2: u32;
    var edgeMapIdx: u32;
    var tileCornerIdx: u32;
    var j_3: i32;
    var k_1: i32;
    var p_4: array<array<f32, 4>, 4>;
    var param_12: array<array<f32, 4>, 4>;
    var param_13: i32;
    var param_14: i32;
    var param_15: array<array<f32, 4>, 4>;
    var param_16: i32;
    var param_17: i32;
    var param_18: array<array<f32, 4>, 4>;
    var param_19: i32;
    var param_20: i32;
    var param_21: array<array<f32, 4>, 4>;
    var param_22: i32;
    var param_23: i32;
    var param_24: i32;
    var pos: vec2<i32>;
    var dstX: i32;
    var srcX: f32;
    var px_3: i32;
    var fx: f32;
    var fx_int: i32;
    var k_2: i32;
    var dstY: i32;
    var srcY: f32;
    var py_2: i32;
    var fy: f32;
    var fy_int: i32;
    var startEdgeMapIdx: i32;
    var i_13: i32;
    var j_4: i32;
    var edge_1: array<array<vec4<f32>, 2>, 2>;
    var w_1: vec4<f32>;
    var param_25: f32;
    var param_26: f32;
    var startTileIdx: i32;
    var i_14: i32;
    var j_5: i32;
    var p_5: array<array<f32, 6>, 6>;
    var baseWeight: f32;
    var opY: f32;
    var param_27: i32;
    var param_28: i32;
    var param_29: array<array<f32, 6>, 6>;
    var param_30: f32;
    var param_31: f32;
    var param_32: i32;
    var param_33: i32;
    var param_34: vec4<f32>;
    var coord: vec2<f32>;
    var dstCoord: vec2<f32>;
    var op: vec4<f32>;
    var y_1: f32;
    var param_35: vec3<f32>;
    var corr: f32;

    let _e148 = (*blockIdx)[0u];
    dstBlockX = bitcast<i32>((32u * _e148));
    let _e152 = (*blockIdx)[1u];
    dstBlockY = bitcast<i32>((24u * _e152));
    let _e155 = dstBlockX;
    let _e159 = unnamed.kScaleX;
    srcBlockStartX = i32(floor((((f32(_e155) + 0.5f) * _e159) - 0.5f)));
    let _e164 = dstBlockY;
    let _e168 = unnamed.kScaleY;
    srcBlockStartY = i32(floor((((f32(_e164) + 0.5f) * _e168) - 0.5f)));
    let _e173 = dstBlockX;
    let _e178 = unnamed.kScaleX;
    srcBlockEndX = i32(ceil((((f32((_e173 + 32i)) + 0.5f) * _e178) - 0.5f)));
    let _e183 = dstBlockY;
    let _e188 = unnamed.kScaleY;
    srcBlockEndY = i32(ceil((((f32((_e183 + 24i)) + 0.5f) * _e188) - 0.5f)));
    let _e193 = srcBlockEndX;
    let _e194 = srcBlockStartX;
    numTilePixelsX = (((_e193 - _e194) + 6i) - 1i);
    let _e198 = srcBlockEndY;
    let _e199 = srcBlockStartY;
    numTilePixelsY = (((_e198 - _e199) + 6i) - 1i);
    let _e203 = numTilePixelsX;
    let _e205 = numTilePixelsX;
    numTilePixelsX = (_e205 + (_e203 & 1i));
    let _e207 = numTilePixelsY;
    let _e209 = numTilePixelsY;
    numTilePixelsY = (_e209 + (_e207 & 1i));
    let _e211 = numTilePixelsX;
    let _e212 = numTilePixelsY;
    numTilePixels = (_e211 * _e212);
    let _e214 = numTilePixelsX;
    numEdgeMapPixelsX = ((_e214 - 6i) + 2i);
    let _e217 = numTilePixelsY;
    numEdgeMapPixelsY = ((_e217 - 6i) + 2i);
    let _e220 = numEdgeMapPixelsX;
    let _e221 = numEdgeMapPixelsY;
    numEdgeMapPixels = (_e220 * _e221);
    let _e223 = (*threadIdx);
    i_11 = (_e223 * 2u);
    loop {
        let _e225 = i_11;
        let _e226 = numTilePixels;
        if (_e225 < (bitcast<u32>(_e226) >> u32(1i))) {
            let _e231 = i_11;
            let _e232 = numTilePixelsX;
            py = ((_e231 / bitcast<u32>(_e232)) * 2u);
            let _e236 = i_11;
            let _e237 = numTilePixelsX;
            px = (_e236 % bitcast<u32>(_e237));
            kShift = -1.5f;
            let _e240 = srcBlockStartX;
            let _e242 = px;
            let _e245 = kShift;
            let _e248 = unnamed.kSrcNormX;
            tx = ((f32((bitcast<u32>(_e240) + _e242)) + _e245) * _e248);
            let _e250 = srcBlockStartY;
            let _e252 = py;
            let _e255 = kShift;
            let _e258 = unnamed.kSrcNormY;
            ty = ((f32((bitcast<u32>(_e250) + _e252)) + _e255) * _e258);
            j_2 = 0i;
            loop {
                let _e260 = j_2;
                if (_e260 < 2i) {
                    k = 0i;
                    loop {
                        let _e262 = k;
                        if (_e262 < 2i) {
                            let _e264 = tx;
                            let _e265 = k;
                            let _e268 = unnamed.kSrcNormX;
                            let _e271 = ty;
                            let _e272 = j_2;
                            let _e275 = unnamed.kSrcNormY;
                            let _e279 = textureSampleLevel(in_texture, samplerLinearClamp, vec2<f32>((_e264 + (f32(_e265) * _e268)), (_e271 + (f32(_e272) * _e275))), 0f);
                            px_1 = _e279;
                            let _e280 = j_2;
                            let _e281 = k;
                            let _e282 = px_1;
                            param_11 = _e282.xyz;
                            let _e284 = getY_u0028_vf3_u003b((&param_11));
                            p_3[_e280][_e281] = _e284;
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e287 = k;
                            k = (_e287 + 1i);
                        }
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e289 = j_2;
                    j_2 = (_e289 + 1i);
                }
            }
            let _e291 = py;
            let _e293 = px;
            idx = ((_e291 * 38u) + _e293);
            let _e295 = idx;
            let _e298 = p_3[0i][0i];
            shPixelsY[_e295] = _e298;
            let _e300 = idx;
            let _e304 = p_3[0i][1i];
            shPixelsY[(_e300 + 1u)] = _e304;
            let _e306 = idx;
            let _e310 = p_3[1i][0i];
            shPixelsY[(_e306 + 38u)] = _e310;
            let _e312 = idx;
            let _e317 = p_3[1i][1i];
            shPixelsY[((_e312 + 38u) + 1u)] = _e317;
            continue;
        } else {
            break;
        }
        continuing {
            let _e319 = i_11;
            i_11 = (_e319 + 256u);
        }
    }
    storageBarrier();
    workgroupBarrier();
    textureBarrier();
    workgroupBarrier();
    let _e321 = (*threadIdx);
    i_12 = (_e321 * 2u);
    loop {
        let _e323 = i_12;
        let _e324 = numEdgeMapPixels;
        if (_e323 < (bitcast<u32>(_e324) >> u32(1i))) {
            let _e329 = i_12;
            let _e330 = numEdgeMapPixelsX;
            py_1 = ((_e329 / bitcast<u32>(_e330)) * 2u);
            let _e334 = i_12;
            let _e335 = numEdgeMapPixelsX;
            px_2 = (_e334 % bitcast<u32>(_e335));
            let _e338 = py_1;
            let _e340 = px_2;
            edgeMapIdx = ((_e338 * 34u) + _e340);
            let _e342 = py_1;
            let _e345 = px_2;
            tileCornerIdx = ((((_e342 + 1u) * 38u) + _e345) + 1u);
            j_3 = 0i;
            loop {
                let _e348 = j_3;
                if (_e348 < 4i) {
                    k_1 = 0i;
                    loop {
                        let _e350 = k_1;
                        if (_e350 < 4i) {
                            let _e352 = j_3;
                            let _e353 = k_1;
                            let _e354 = tileCornerIdx;
                            let _e355 = j_3;
                            let _e359 = k_1;
                            let _e363 = shPixelsY[((_e354 + bitcast<u32>((_e355 * 38i))) + bitcast<u32>(_e359))];
                            p_4[_e352][_e353] = _e363;
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e366 = k_1;
                            k_1 = (_e366 + 1i);
                        }
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e368 = j_3;
                    j_3 = (_e368 + 1i);
                }
            }
            let _e370 = edgeMapIdx;
            let _e371 = p_4;
            param_12 = _e371;
            param_13 = 0i;
            param_14 = 0i;
            let _e372 = GetEdgeMap_u0028_f1_u005b_4_u005d_u005b_4_u005d_u003b_i1_u003b_i1_u003b((&param_12), (&param_13), (&param_14));
            shEdgeMap[_e370] = _e372;
            let _e374 = edgeMapIdx;
            let _e376 = p_4;
            param_15 = _e376;
            param_16 = 0i;
            param_17 = 1i;
            let _e377 = GetEdgeMap_u0028_f1_u005b_4_u005d_u005b_4_u005d_u003b_i1_u003b_i1_u003b((&param_15), (&param_16), (&param_17));
            shEdgeMap[(_e374 + 1u)] = _e377;
            let _e379 = edgeMapIdx;
            let _e381 = p_4;
            param_18 = _e381;
            param_19 = 1i;
            param_20 = 0i;
            let _e382 = GetEdgeMap_u0028_f1_u005b_4_u005d_u005b_4_u005d_u003b_i1_u003b_i1_u003b((&param_18), (&param_19), (&param_20));
            shEdgeMap[(_e379 + 34u)] = _e382;
            let _e384 = edgeMapIdx;
            let _e387 = p_4;
            param_21 = _e387;
            param_22 = 1i;
            param_23 = 1i;
            let _e388 = GetEdgeMap_u0028_f1_u005b_4_u005d_u005b_4_u005d_u003b_i1_u003b_i1_u003b((&param_21), (&param_22), (&param_23));
            shEdgeMap[((_e384 + 34u) + 1u)] = _e388;
            continue;
        } else {
            break;
        }
        continuing {
            let _e390 = i_12;
            i_12 = (_e390 + 256u);
        }
    }
    let _e392 = (*threadIdx);
    param_24 = bitcast<i32>(_e392);
    LoadFilterBanksSh_u0028_i1_u003b((&param_24));
    storageBarrier();
    workgroupBarrier();
    textureBarrier();
    workgroupBarrier();
    let _e394 = (*threadIdx);
    let _e397 = (*threadIdx);
    pos = vec2<i32>(bitcast<i32>((_e394 % 32u)), bitcast<i32>((_e397 / 32u)));
    let _e401 = dstBlockX;
    let _e403 = pos[0u];
    dstX = (_e401 + _e403);
    let _e405 = dstX;
    let _e409 = unnamed.kScaleX;
    srcX = (((0.5f + f32(_e405)) * _e409) - 0.5f);
    let _e412 = srcX;
    let _e414 = srcBlockStartX;
    px_3 = i32((floor(_e412) - f32(_e414)));
    let _e418 = srcX;
    let _e419 = srcX;
    fx = (_e418 - floor(_e419));
    let _e422 = fx;
    fx_int = i32((_e422 * 64f));
    k_2 = 0i;
    loop {
        let _e425 = k_2;
        if (_e425 < 6i) {
            let _e427 = dstBlockY;
            let _e429 = pos[1u];
            let _e431 = k_2;
            dstY = ((_e427 + _e429) + (_e431 * 4i));
            let _e434 = dstY;
            let _e438 = unnamed.kScaleY;
            srcY = (((0.5f + f32(_e434)) * _e438) - 0.5f);
            let _e441 = srcY;
            let _e443 = srcBlockStartY;
            py_2 = i32((floor(_e441) - f32(_e443)));
            let _e447 = srcY;
            let _e448 = srcY;
            fy = (_e447 - floor(_e448));
            let _e451 = fy;
            fy_int = i32((_e451 * 64f));
            let _e454 = py_2;
            let _e456 = px_3;
            startEdgeMapIdx = ((_e454 * 34i) + _e456);
            i_13 = 0i;
            loop {
                let _e458 = i_13;
                if (_e458 < 2i) {
                    j_4 = 0i;
                    loop {
                        let _e460 = j_4;
                        if (_e460 < 2i) {
                            let _e462 = i_13;
                            let _e463 = j_4;
                            let _e464 = startEdgeMapIdx;
                            let _e465 = i_13;
                            let _e468 = j_4;
                            let _e471 = shEdgeMap[((_e464 + (_e465 * 34i)) + _e468)];
                            edge_1[_e462][_e463] = _e471;
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e474 = j_4;
                            j_4 = (_e474 + 1i);
                        }
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e476 = i_13;
                    i_13 = (_e476 + 1i);
                }
            }
            let _e478 = edge_1;
            let _e479 = fx;
            param_25 = _e479;
            let _e480 = fy;
            param_26 = _e480;
            let _e481 = GetInterpEdgeMap_u0028_vf4_u005b_2_u005d_u005b_2_u005d_u003b_f1_u003b_f1_u003b(_e478, (&param_25), (&param_26));
            w_1 = (_e481 * 1f);
            let _e483 = py_2;
            let _e485 = px_3;
            startTileIdx = ((_e483 * 38i) + _e485);
            i_14 = 0i;
            loop {
                let _e487 = i_14;
                if (_e487 < 6i) {
                    j_5 = 0i;
                    loop {
                        let _e489 = j_5;
                        if (_e489 < 6i) {
                            let _e491 = i_14;
                            let _e492 = j_5;
                            let _e493 = startTileIdx;
                            let _e494 = i_14;
                            let _e497 = j_5;
                            let _e500 = shPixelsY[((_e493 + (_e494 * 38i)) + _e497)];
                            p_5[_e491][_e492] = _e500;
                            continue;
                        } else {
                            break;
                        }
                        continuing {
                            let _e503 = j_5;
                            j_5 = (_e503 + 1i);
                        }
                    }
                    continue;
                } else {
                    break;
                }
                continuing {
                    let _e505 = i_14;
                    i_14 = (_e505 + 1i);
                }
            }
            let _e508 = w_1[0u];
            let _e511 = w_1[1u];
            let _e514 = w_1[2u];
            let _e517 = w_1[3u];
            baseWeight = ((((1f - _e508) - _e511) - _e514) - _e517);
            opY = 0f;
            let _e519 = p_5;
            let _e520 = fx_int;
            param_27 = _e520;
            let _e521 = fy_int;
            param_28 = _e521;
            let _e522 = FilterNormal_u0028_f1_u005b_6_u005d_u005b_6_u005d_u003b_i1_u003b_i1_u003b(_e519, (&param_27), (&param_28));
            let _e523 = baseWeight;
            let _e525 = opY;
            opY = (_e525 + (_e522 * _e523));
            let _e527 = p_5;
            param_29 = _e527;
            let _e528 = fx;
            param_30 = _e528;
            let _e529 = fy;
            param_31 = _e529;
            let _e530 = fx_int;
            param_32 = _e530;
            let _e531 = fy_int;
            param_33 = _e531;
            let _e532 = w_1;
            param_34 = _e532;
            let _e533 = AddDirFilters_u0028_f1_u005b_6_u005d_u005b_6_u005d_u003b_f1_u003b_f1_u003b_i1_u003b_i1_u003b_vf4_u003b((&param_29), (&param_30), (&param_31), (&param_32), (&param_33), (&param_34));
            let _e534 = opY;
            opY = (_e534 + _e533);
            let _e536 = srcX;
            let _e539 = unnamed.kSrcNormX;
            let _e541 = srcY;
            let _e544 = unnamed.kSrcNormY;
            coord = vec2<f32>(((_e536 + 0.5f) * _e539), ((_e541 + 0.5f) * _e544));
            let _e547 = dstX;
            let _e549 = dstY;
            dstCoord = vec2<f32>(f32(_e547), f32(_e549));
            let _e552 = coord;
            let _e553 = textureSampleLevel(in_texture, samplerLinearClamp, _e552, 0f);
            op = _e553;
            let _e555 = op[0u];
            let _e557 = op[1u];
            let _e559 = op[2u];
            param_35 = vec3<f32>(_e555, _e557, _e559);
            let _e561 = getY_u0028_vf3_u003b((&param_35));
            y_1 = _e561;
            let _e562 = opY;
            let _e564 = y_1;
            corr = ((_e562 * 1f) - _e564);
            let _e566 = corr;
            let _e568 = op[0u];
            op[0u] = (_e568 + _e566);
            let _e571 = corr;
            let _e573 = op[1u];
            op[1u] = (_e573 + _e571);
            let _e576 = corr;
            let _e578 = op[2u];
            op[2u] = (_e578 + _e576);
            let _e581 = dstCoord;
            let _e583 = op;
            textureStore(out_texture, vec2<i32>(_e581), _e583);
            continue;
        } else {
            break;
        }
        continuing {
            let _e584 = k_2;
            k_2 = (_e584 + 1i);
        }
    }
    return;
}

fn main_1() {
    var param_36: vec2<u32>;
    var param_37: u32;

    let _e63 = gl_WorkGroupID_1;
    param_36 = _e63.xy;
    let _e66 = gl_LocalInvocationID_1[0u];
    param_37 = _e66;
    NVScaler_u0028_vu2_u003b_u1_u003b((&param_36), (&param_37));
    return;
}

@compute @workgroup_size(128, 1, 1)
fn main(@builtin(workgroup_id) gl_WorkGroupID: vec3<u32>, @builtin(local_invocation_id) gl_LocalInvocationID: vec3<u32>) {
    gl_WorkGroupID_1 = gl_WorkGroupID;
    gl_LocalInvocationID_1 = gl_LocalInvocationID;
    main_1();
}
