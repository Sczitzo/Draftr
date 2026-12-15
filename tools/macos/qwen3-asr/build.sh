#!/usr/bin/env bash
# Builds Draftr's native macOS arm64 Qwen3-ASR persistent stdio server
# against antirez/qwen-asr (MIT) + Apple Accelerate BLAS (no cmake, no Python).
set -euo pipefail

export DEVELOPER_DIR="${DEVELOPER_DIR:-/Library/Developer/CommandLineTools}"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
UPSTREAM_REPO="https://github.com/antirez/qwen-asr.git"
UPSTREAM_COMMIT="924694251d9e0f18e5d86bbd06aa3ab5f870002d"

INSTALL_DIR="${1:-$HOME/Library/Application Support/Draftr/runtimes/qwen3-asr}"
OUT_BIN="$INSTALL_DIR/draftr-qwen3-asr-server"

TMP_SRC="$(mktemp -d /tmp/draftr-qwen-asr-build.XXXXXX)"
trap 'rm -rf "$TMP_SRC"' EXIT

echo "Cloning antirez/qwen-asr ($UPSTREAM_COMMIT)..."
git clone --quiet "$UPSTREAM_REPO" "$TMP_SRC/repo"
git -C "$TMP_SRC/repo" checkout --quiet "$UPSTREAM_COMMIT"

CFLAGS="-Wall -Wextra -O3 -march=native -ffast-math -DUSE_BLAS -DACCELERATE_NEW_LAPACK"
LDFLAGS="-lm -lpthread -framework Accelerate"

SRCS=(
    qwen_asr.c
    qwen_asr_kernels.c
    qwen_asr_kernels_generic.c
    qwen_asr_kernels_neon.c
    qwen_asr_kernels_avx.c
    qwen_asr_audio.c
    qwen_asr_encoder.c
    qwen_asr_decoder.c
    qwen_asr_tokenizer.c
    qwen_asr_safetensors.c
)

OBJS=()
for src in "${SRCS[@]}"; do
    obj="$TMP_SRC/${src%.c}.o"
    # shellcheck disable=SC2086
    clang $CFLAGS -I"$TMP_SRC/repo" -c "$TMP_SRC/repo/$src" -o "$obj"
    OBJS+=("$obj")
done

# shellcheck disable=SC2086
clang $CFLAGS -I"$TMP_SRC/repo" \
    -c "$SCRIPT_DIR/draftr_qwen3_asr_server.c" \
    -o "$TMP_SRC/draftr_qwen3_asr_server.o"

mkdir -p "$INSTALL_DIR"
# shellcheck disable=SC2086
clang $CFLAGS -o "$OUT_BIN.tmp" \
    "${OBJS[@]}" "$TMP_SRC/draftr_qwen3_asr_server.o" \
    $LDFLAGS
chmod +x "$OUT_BIN.tmp"
mv -f "$OUT_BIN.tmp" "$OUT_BIN"

echo "Installed: $OUT_BIN"
ls -lh "$OUT_BIN"
