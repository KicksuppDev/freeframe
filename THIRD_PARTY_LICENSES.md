# Third-party licences

## AMD FidelityFX Super Resolution 1 (FSR 1)

`crates/freeframe-core/src/shaders/easu.wgsl` and `rcas.wgsl` are WGSL ports
of EASU and RCAS from AMD's `ffx_fsr1.h`.

```
Copyright (c) 2021 Advanced Micro Devices, Inc. All rights reserved.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
```

## NVIDIA Image Scaling (NIS) SDK v1.0.3

`crates/freeframe-core/src/shaders/nis.wgsl` is generated from `NIS_Main.glsl`
and `NIS_Scaler.h`, `src/nis_coef.rs` holds the filter tables from
`NIS_Config.h`, and `src/nis.rs` ports `NVScalerUpdateConfig`, all from
https://github.com/NVIDIAGameWorks/NVIDIAImageScaling.

```
The MIT License(MIT)

Copyright(c) 2022 NVIDIA CORPORATION & AFFILIATES. All rights reserved.

Permission is hereby granted, free of charge, to any person obtaining a copy of
this software and associated documentation files(the "Software"), to deal in
the Software without restriction, including without limitation the rights to
use, copy, modify, merge, publish, distribute, sublicense, and / or sell copies of
the Software, and to permit persons to whom the Software is furnished to do so,
subject to the following conditions :

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS
FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER
IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN
CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## Rust crates

Dependencies are pulled by Cargo and keep their own licences. Checked on
2026-12-20 with `cargo metadata`: all are MIT, Apache-2.0, BSD, Zlib, ISC,
Unicode-3.0, BSL-1.0, MPL-2.0 or dual-licensed with one of those, and the
egui default fonts (OFL-1.1, Ubuntu Font Licence). All can be distributed in
a GPL-3.0 program. Notable ones: `wgpu` (MIT/Apache-2.0), `winit`
(Apache-2.0), `egui`/`eframe` (MIT/Apache-2.0), `x11rb` (MIT/Apache-2.0),
`windows-capture` (MIT).

## Not used

- Lossless Scaling and lsfg-vk: no code, shaders or models are used
  (lsfg-vk is now CC BY-NC-ND 4.0, which forbids modified redistribution).
- NVIDIA DLSS and Intel XeSS SDKs: closed binaries under their own licences.
