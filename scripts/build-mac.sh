#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

WHISPER_TAG="${DRAFTR_WHISPER_TAG:-v1.9.6}"
VERSION="$(sed -nE 's/^version = "([^"]+)"/\1/p' Cargo.toml | head -n 1)"
if [[ -z "$VERSION" ]]; then
    echo "Could not read version from Cargo.toml" >&2
    exit 1
fi

echo "==> Building Draftr v${VERSION} for Apple Silicon (arm64)"

WHISPER_SRC="$ROOT/target/macos-whisper-src"
WHISPER_BUILD="$ROOT/target/macos-whisper-build"
if [[ ! -f "$WHISPER_SRC/CMakeLists.txt" ]]; then
    rm -rf "$WHISPER_SRC"
    git clone --depth 1 --branch "$WHISPER_TAG" https://github.com/ggml-org/whisper.cpp.git "$WHISPER_SRC"
fi

NCPU="$(sysctl -n hw.ncpu 2>/dev/null || echo 4)"
cmake -S "$ROOT/tools/macos" -B "$WHISPER_BUILD" \
    -DCMAKE_BUILD_TYPE=Release \
    -DWHISPER_SRC_DIR="$WHISPER_SRC"
cmake --build "$WHISPER_BUILD" --config Release -j "$NCPU"

WORKER_BIN="$WHISPER_BUILD/bin/draftr-whisper-worker"
if [[ ! -x "$WORKER_BIN" ]]; then
    echo "Missing built worker at $WORKER_BIN" >&2
    exit 1
fi

echo "==> Building Rust release binaries (draftr, draftr-cli)"
cargo build --release --locked --bin draftr --bin draftr-cli

APPLE_SPEECH_BIN=""
SDK_VERSION="$(xcrun --show-sdk-version 2>/dev/null || echo 0)"
SDK_MAJOR="${SDK_VERSION%%.*}"
if [[ "${SDK_MAJOR:-0}" -ge 26 ]] && [[ -f "$ROOT/tools/macos/draftr_apple_speech.swift" ]]; then
    echo "==> Building Apple SpeechAnalyzer helper (SDK ${SDK_VERSION})"
    APPLE_SPEECH_BIN="$ROOT/target/release/draftr-apple-speech"
    swiftc -O -parse-as-library -target arm64-apple-macosx26.0 \
        "$ROOT/tools/macos/draftr_apple_speech.swift" \
        -o "$APPLE_SPEECH_BIN"
fi

ICONSET_DIR="$ROOT/target/macos-icon/draftr.iconset"
ICNS_PATH="$ROOT/target/macos-icon/draftr.icns"
rm -rf "$ICONSET_DIR"
mkdir -p "$ICONSET_DIR"

make_icon() {
    local src="$1"
    local px="$2"
    local out="$3"
    sips -z "$px" "$px" "$src" --out "$ICONSET_DIR/$out" >/dev/null
}

make_icon "$ROOT/assets/draftr-icon-small.png" 16  "icon_16x16.png"
make_icon "$ROOT/assets/draftr-icon-small.png" 32  "icon_16x16@2x.png"
make_icon "$ROOT/assets/draftr-icon-small.png" 32  "icon_32x32.png"
make_icon "$ROOT/assets/draftr-icon.png"       64  "icon_32x32@2x.png"
make_icon "$ROOT/assets/draftr-icon.png"       128 "icon_128x128.png"
make_icon "$ROOT/assets/draftr-icon.png"       256 "icon_128x128@2x.png"
make_icon "$ROOT/assets/draftr-icon.png"       256 "icon_256x256.png"
make_icon "$ROOT/assets/draftr-icon.png"       512 "icon_256x256@2x.png"
make_icon "$ROOT/assets/draftr-icon.png"       512 "icon_512x512.png"
make_icon "$ROOT/assets/draftr-icon.png"       1024 "icon_512x512@2x.png"
iconutil -c icns "$ICONSET_DIR" -o "$ICNS_PATH"

APP_DIR="$ROOT/dist/Draftr.app"
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Helpers" "$APP_DIR/Contents/Resources"

cp "$ROOT/target/release/draftr" "$APP_DIR/Contents/MacOS/draftr"
cp "$WORKER_BIN" "$APP_DIR/Contents/Helpers/draftr-whisper-worker"
cp "$ROOT/target/release/draftr-cli" "$APP_DIR/Contents/Helpers/draftr-cli"
if [[ -n "$APPLE_SPEECH_BIN" && -x "$APPLE_SPEECH_BIN" ]]; then
    cp "$APPLE_SPEECH_BIN" "$APP_DIR/Contents/Helpers/draftr-apple-speech"
    chmod +x "$APP_DIR/Contents/Helpers/draftr-apple-speech"
fi
cp "$ICNS_PATH" "$APP_DIR/Contents/Resources/draftr.icns"
sed "s/__VERSION__/${VERSION}/g" "$ROOT/tools/macos/Info.plist.template" > "$APP_DIR/Contents/Info.plist"
chmod +x "$APP_DIR/Contents/MacOS/draftr" "$APP_DIR/Contents/Helpers/draftr-whisper-worker" "$APP_DIR/Contents/Helpers/draftr-cli"

SIGN_ID="${DRAFTR_MAC_SIGN_IDENTITY:-Draftr Local Signer}"
if security find-identity -v -p codesigning 2>/dev/null | grep -Fq "\"$SIGN_ID\""; then
    echo "==> Signing Draftr.app with personal identity '$SIGN_ID'"
    DESIGNATED="designated => identifier \"com.sczitzo.draftr\" and certificate leaf[subject.CN] = \"${SIGN_ID}\""
    codesign --force --sign "$SIGN_ID" "$APP_DIR/Contents/Helpers/draftr-whisper-worker"
    codesign --force --sign "$SIGN_ID" "$APP_DIR/Contents/Helpers/draftr-cli"
    if [[ -x "$APP_DIR/Contents/Helpers/draftr-apple-speech" ]]; then
        codesign --force --sign "$SIGN_ID" "$APP_DIR/Contents/Helpers/draftr-apple-speech"
    fi
    codesign --force --sign "$SIGN_ID" -r="$DESIGNATED" "$APP_DIR"
else
    echo "==> Personal cert '$SIGN_ID' not found; applying ad-hoc signature (-s -)"
    codesign --force --sign - "$APP_DIR/Contents/Helpers/draftr-whisper-worker"
    codesign --force --sign - "$APP_DIR/Contents/Helpers/draftr-cli"
    if [[ -x "$APP_DIR/Contents/Helpers/draftr-apple-speech" ]]; then
        codesign --force --sign - "$APP_DIR/Contents/Helpers/draftr-apple-speech"
    fi
    codesign --force --sign - "$APP_DIR"
fi

DMG_STAGE="$ROOT/target/macos-dmg-stage"
DMG_OUT="$ROOT/dist/Draftr-macos-arm64.dmg"
rm -rf "$DMG_STAGE" "$DMG_OUT"
mkdir -p "$DMG_STAGE"
cp -R "$APP_DIR" "$DMG_STAGE/Draftr.app"
ln -s /Applications "$DMG_STAGE/Applications"

hdiutil create -volname "Draftr" -srcfolder "$DMG_STAGE" -ov -format UDZO "$DMG_OUT" >/dev/null
rm -rf "$DMG_STAGE"

ls -lh "$DMG_OUT"
shasum -a 256 "$DMG_OUT"
