# How FreeFrame works

## Processes

```
freeframe (settings app, egui)
   │  writes settings.toml, starts/stops
   ▼
freeframe-overlay  ── capture thread ──► newest frame slot
   │                                         │
   │  main thread: upload → Processor (GPU) → present N frames, paced
   ▼
status.toml (read by the app: fps, sizes, errors)
```

Settings and status live in the user config folder
(`~/.config/freeframe/` on Linux, `%APPDATA%\FreeFrame\freeframe\config\` on Windows).

## GPU pipeline (`freeframe-core`)

Per captured frame (all compute shaders, `src/shaders/`):

1. **Upscale**: `nis.wgsl` (NVIDIA Image Scaling, 1x to 2x, sharpens by
   itself), or `easu.wgsl` (FSR 1 EASU) / `simple.wgsl` (bilinear / nearest)
   followed by `rcas.wgsl` (FSR 1 RCAS sharpening), into a ring of two output
   frames. `tools/gen-nis.sh` regenerates the NIS shader from NVIDIA's SDK.
2. **Luma pyramid**: `luma.wgsl` (half resolution), `down.wgsl` until ~96 px wide.
3. **Motion**, both directions (A→B and B→A), coarsest level first:
   `flow.wgsl` does block matching (8×8 patches, one vector per 4×4 block)
   with a full search at the coarsest level, then candidates from the parent
   level plus a small local search; `median.wgsl` (neighbour propagation)
   re-tests each block with its neighbours' vectors. Flow quality picks the
   finest level: Quality = level 0, Balanced/Performance = level 1.
   With "Use the NVIDIA optical flow engine" on, steps 2–3 are replaced by
   `pack.wgsl` → `VK_NV_optical_flow` (forward and backward, one vector per
   4×4 block of level 0, see `nvof.rs`) → `unpack.wgsl`.
4. **Interpolate**: `interp.wgsl` builds frames at t = 1/n … (n−1)/n from the two
   upscaled frames using Super SloMo's intermediate-flow approximation and
   forward/backward consistency weights for occlusions.

The overlay then shows the generated frames and finally the real frame, spread
evenly over the measured time between captured frames. This adds about one
captured frame of latency, as with every interpolation-based frame generator.

## Test results so far (software Vulkan, no real GPU)

- Synthetic test (panning text + moving textured block): generated middle frame
  31 dB PSNR against the true frame; a 50/50 blend scores 20 dB.
- Known artefact: smearing in areas that a moving object uncovers.
- 720p → 1080p with 2x generation: 93 ms per frame on CPU emulation (lavapipe);
  real-GPU timing is still to be measured.
- Full Linux session (Xvfb + compositor, glxgears as the "game"): window picked,
  captured, upscaled 640×360 → 1920×1080, output exactly 2× the captured rate.

## Roadmap

1. **Measure on real hardware**: BIGFOOT on CachyOS (Proton) and Windows 11;
   tune flow parameters and pacing.
2. **Zero-copy capture on Windows**: share the WGC D3D11 texture with wgpu's
   DX12 device instead of copying through the CPU.
3. **Linux Vulkan layer**: a layer (like MangoHud) that hooks
   `vkQueuePresentKHR` inside the game. Proton runs BIGFOOT through
   DXVK/VKD3D on Vulkan, so this works there, removes capture latency and
   works under native Wayland. Same shaders, compiled to SPIR-V with naga.
4. **NVIDIA hardware optical flow**: first version done (`nvof.rs`, opt-in,
   RTX 30+), through the public `VK_NV_optical_flow` Vulkan extension. The
   Optical Flow SDK itself is not used: its DesignWorks licence forbids use
   that makes it subject to an open source licence. Still to do: test and tune
   on real RTX cards, use its cost output for occlusion weights, and run it
   at full instead of half resolution on fast cards.
5. **Better frame generation**: occlusion-aware splatting, fractional
   frame pacing in Auto mode (today it picks a whole number of frames per
   game frame), smarter HUD masks (still areas are already kept
   sharp: the interpolation shader shows a pixel as it is where a 3x3
   neighbourhood is unchanged between the two real frames), and optionally a small neural refiner.
6. **More scalers**: xBR/Anime4K-style modes,
   per-game profiles, a global hotkey.
7. **Games that already ship DLSS/FSR2/XeSS**: optional OptiScaler-style
   upscaler swap (check OptiScaler's licence before reusing anything).
8. **macOS**: ScreenCaptureKit capture + Metal via wgpu.
