#!/bin/sh
# Regenerates crates/freeframe-core/src/shaders/nis.wgsl and src/nis_coef.rs
# from a checkout of the NVIDIA Image Scaling SDK (MIT licence).
# Needs glslangValidator (glslang) and naga (cargo install naga-cli).
# Usage: tools/gen-nis.sh /path/to/NVIDIAImageScaling
set -eu
SDK="$1/NIS"
OUT="$(cd "$(dirname "$0")/.." && pwd)/crates/freeframe-core/src"
TMP="$(mktemp -d)"
cp "$SDK/NIS_Scaler.h" "$TMP/"
sed -e '/GL_EXT_shader_16bit_storage/d' -e '/GL_EXT_shader_explicit_arithmetic_types/d' \
    -e 's/layout(set=0,binding=3) uniform writeonly image2D out_texture;/layout(set=0,binding=3, rgba8) uniform writeonly image2D out_texture;/' \
    "$SDK/NIS_Main.glsl" > "$TMP/nis_main.glsl"
glslangValidator -V --target-env vulkan1.1 -S comp -DNIS_SCALER=1 -DNIS_USE_HALF_PRECISION=0 \
    -DNIS_BLOCK_WIDTH=32 -DNIS_BLOCK_HEIGHT=24 -DNIS_THREAD_GROUP_SIZE=128 -DNIS_HDR_MODE=0 \
    "$TMP/nis_main.glsl" -o "$TMP/nis.spv"
naga "$TMP/nis.spv" "$TMP/nis.wgsl"
echo "Generated $TMP/nis.wgsl; prepend the licence header from the current nis.wgsl and copy it to $OUT/shaders/."
echo "Coefficient tables: copy coef_scale and coef_usm from $SDK/NIS_Config.h into $OUT/nis_coef.rs."
