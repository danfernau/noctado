#!/bin/sh
# Signs the programs inside the app. Tauri signs only the app itself, and Apple notarizes
# nothing that contains a program without a real signature. Runs right before bundling.
set -eu
cd "$(dirname "$0")/../src-tauri"
: "${APPLE_SIGNING_IDENTITY:?}"
sign() { codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$@"; }
sign binaries/llama/*.dylib binaries/llama/llama-server
# Listens to the microphone, which needs its own permission.
sign --entitlements Entitlements.plist binaries/speech/noctado-speech
