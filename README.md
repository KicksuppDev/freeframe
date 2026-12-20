# FreeFrame

Free, open source upscaling and frame generation for windowed games, in the
spirit of Lossless Scaling. Windows 11 and Linux (Arch / CachyOS first).
Working name; rename it whenever you like.

**Status: early prototype (0.1).** The whole chain works on Linux in testing
(pick a window → capture → FSR 1 upscale → generated frames → overlay), but it
has not yet been run on a real GPU or on Windows. First target game: BIGFOOT.

## What it does

1. Captures a game window (Windows Graphics Capture on Windows 11, X11 /
   XWayland on Linux; Proton and Wine games are XWayland windows on KDE
   Plasma Wayland too).
2. Upscales each frame with **AMD FSR 1** (EASU + RCAS sharpening), bilinear,
   or integer/nearest for pixel art.
3. Estimates motion between frames on the GPU (hierarchical block matching,
   forward and backward) and synthesises **2x, 3x or 4x** frames with
   motion-compensated interpolation.
4. Shows the result full screen in a borderless, click-through window on top
   of the game.

All GPU work is WGSL compute shaders run through `wgpu` (Vulkan on Linux,
DirectX 12 on Windows, Metal later for macOS).

## What it can't do, and why

| Technology | Needs from the game | Works on "any game"? | In FreeFrame |
|---|---|---|---|
| FSR 1, NIS | only the finished image | yes | FSR 1 now, NIS later |
| Frame generation from captured frames (like LSFG) | only the finished image | yes | yes, our own algorithm |
| DLSS / DLSS Frame Generation | motion vectors, depth, camera jitter from the engine; NVIDIA's closed SDK | **no** | not possible this way |
| XeSS | the same engine data; Intel's closed, Windows-only SDK | **no** | not possible this way |
| FSR 2 / 3 / 4 | the same engine data | **no** | not possible this way |

DLSS, XeSS and FSR 2+ are temporal: they rebuild detail from the game's own
motion vectors and depth, which never reach a captured image. Mods such as
OptiScaler swap these upscalers *inside games that already ship one*, which is
a possible later add-on for such games, but BIGFOOT has none to swap. The
NVIDIA and Intel SDKs are also closed binaries under their own licences.

## Using it with BIGFOOT

1. In BIGFOOT's video settings pick **Windowed** or **Borderless windowed**
   (not exclusive fullscreen) and a lower resolution, for example 1280×720 on
   a 1080p screen or 1920×1080 on a 1440p/4K screen.
2. Cap the game's frame rate to a steady value it can hold (for example 40 or
   60), in game or with MangoHud on Linux. Frame generation looks best with
   even frame times.
3. Open **FreeFrame**, choose FSR 1 and 2x, press **Scale**, then click the
   game window within 3 seconds. Press **Stop** in FreeFrame to end.

Linux note: the overlay is an X11 window so that it can stay above the game
and let clicks through. Keep the game windowed; KDE puts a *fullscreen* game
above every other window.

## Building

Requires Rust 1.95 or newer (`rustup`).

### Arch / CachyOS

```sh
sudo pacman -S --needed rust vulkan-icd-loader libx11 libxcb
cargo build --release
./target/release/freeframe
```

Or build a package: `cd packaging/arch && makepkg -si` (see the PKGBUILD).

### Windows 11

Install Rust with the MSVC toolchain from rustup.rs, then:

```powershell
cargo build --release
.\target\release\freeframe.exe
```

`freeframe.exe` (settings) and `freeframe-overlay.exe` must stay in the same
folder.

### Trying the algorithms on images

```sh
freeframe-cli upscale in.png out.png --scale 2 --mode fsr --sharpness 0.5
freeframe-cli synth any.png test          # makes test_0/1/2.png with known motion
freeframe-cli interp test_0.png test_2.png mid   # compare mid_1.png with test_1.png
freeframe-cli bench --width 1280 --height 720 --scale 1.5 --multiplier 2
```

`cargo test` runs GPU checks of FSR and frame generation (they skip if no GPU).

## Layout

- `crates/freeframe-core`: settings, GPU pipeline, WGSL shaders.
- `crates/freeframe-overlay`: capture, pacing, presenting (one process per scaling session).
- `crates/freeframe-app`: the settings app (egui); starts and stops the overlay.
- `crates/freeframe-cli`: image tools and benchmark.
- `docs/ARCHITECTURE.md`: how it works and what comes next.

## Licence

GPL-3.0-or-later (see `LICENSE`), so every copy stays free and open. The FSR 1
shader ports are derived from AMD's MIT-licensed code; see
`THIRD_PARTY_LICENSES.md`. No code or shaders from Lossless Scaling or
lsfg-vk are used.
