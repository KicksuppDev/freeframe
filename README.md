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
2. Upscales each frame with **NVIDIA Image Scaling (NIS)** (the default, for
   1x to 2x), **AMD FSR 1** (EASU + RCAS sharpening), bilinear, or
   integer/nearest for pixel art.
3. Estimates motion between frames on the GPU (hierarchical block matching
   with sub-pixel refinement, forward and backward) and synthesises **2x, 3x
   or 4x** frames with motion-compensated interpolation, or **Auto**, which
   picks the most that your screen's refresh rate can show (for example 2x
   for a 60 fps game on a 144 Hz screen) and adjusts as the game's frame rate
   changes. Still parts like the HUD are kept sharp, and scene cuts and menus
   that pop up are shown as they are instead of being blended.
4. Shows the result full screen in a borderless, click-through window on top
   of the game.

All GPU work is WGSL compute shaders run through `wgpu` (Vulkan on Linux,
DirectX 12 on Windows, Metal later for macOS).

## What it can't do, and why

| Technology | Needs from the game | Works on "any game"? | In FreeFrame |
|---|---|---|---|
| FSR 1, NIS | only the finished image | yes | both |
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
3. Open **FreeFrame** and pick NIS (or FSR 1) and Auto or 2x. Then either
   press **Ctrl+Alt+S** while the game has focus, or press **Scale** and
   click the game window within 3 seconds. Press **Ctrl+Alt+S** again, or
   **Stop** in FreeFrame, to end. The hotkey works while the FreeFrame app is
   open, even minimised; on Linux it works in X11/XWayland games, which
   includes Proton games on KDE Wayland.

Linux note: the overlay is an X11 window so that it can stay above the game
and let clicks through. Keep the game windowed; KDE puts a *fullscreen* game
above every other window.

**The mouse while upscaling:** clicks go to the real game window, which keeps
its smaller size. With "Line up the mouse with the upscaled picture" on (the
default, Linux for now), FreeFrame hides the real cursor and draws it on the
upscaled picture where it really is over the game, so what you click is what
you see. Clicks outside the game window's area are ignored rather than
landing on your desktop. With upscaling off (frame generation only), the
picture sits exactly over the game window, so nothing needs remapping.

**Multiple monitors:** with "Keep the mouse inside the game window while it's
focused" on (the default), the mouse can't leave the game window while the
game has focus, so it can't drift onto another monitor. Switch away from the
game (Alt+Tab) and the mouse is free again. On Linux this moves the pointer
back to the game's edge; on Windows it uses the system's own cursor clip.

**HUD and menus during frame generation:** captured frames don't tell the HUD
apart from the game, so motion estimation can drag a still health bar or
subtitle along with the scene behind it. "Keep the HUD and other still parts
sharp" (on by default) shows anything that is the same in both real frames
as it is, and only moves what actually moved. HUD pieces that animate or
fade still go through frame generation as before.

## NVIDIA cards

NVIDIA is the main target. FreeFrame picks an NVIDIA card automatically when
there is one (handy on laptops with both Intel/AMD and NVIDIA graphics); you
can choose another under **Display → Graphics card**. NIS, NVIDIA's own open
source spatial upscaler, is the default upscaler on every card.

**Optical flow engine (experimental):** on RTX 30 series and newer cards,
"Use the NVIDIA optical flow engine" under Frame generation estimates motion
on the card's dedicated optical flow hardware instead of with shaders. It
uses the public Vulkan extension `VK_NV_optical_flow` that NVIDIA's driver
provides (no NVIDIA SDK is included: its licence doesn't allow use in open
source projects). On Windows this setting makes FreeFrame use Vulkan instead
of DirectX 12. If the card, driver or setup can't do it, FreeFrame quietly
uses the shader version; the app shows which one is running. RTX 20 series
cards don't offer this extension, so they use the shaders.

On Linux (Wayland), use NVIDIA driver 555 or newer, Xwayland 24.1+ and Plasma
6.1+: these bring explicit sync, which Proton games and the FreeFrame overlay
(both XWayland windows) need to show frames without flicker or stutter.
CachyOS ships them by default (`nvidia-open` or `nvidia` packages);
`nvidia-smi` shows your driver version.

## Updating

The settings app checks GitHub for a newer release when it opens (you can
turn that off) and has a **Check for updates** button. **Update to x.y.z**
downloads the build for your system, checks it against the release's
`SHA256SUMS`, replaces the program files and offers a restart. If you
installed FreeFrame with the Arch package (files in `/usr/bin`), update it
with pacman instead. Updates need the GitHub repository to be public; while
it's private, GitHub won't share its releases with the app.

## Making a release (ready-to-run downloads)

Releases publish themselves. Raise `version` in the top-level `Cargo.toml`
(for example to `0.1.2`), run `cargo build` once so `Cargo.lock` updates, and
push to main. The **Release** workflow sees a version without a release,
builds Linux and Windows, and publishes `freeframe-<version>-linux-x86_64.tar.gz`,
`freeframe-<version>-windows-x86_64.zip` and `SHA256SUMS`. The app then offers
the update. Pushes that keep the same version publish nothing.

To rebuild the current version's downloads by hand, open **Actions**, choose
**Release**, then **Run workflow**.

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
