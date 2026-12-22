#!/bin/sh
# Loads the pinned llama.cpp build that ships inside the app (MIT).
set -eu
TAG=b13368
SHA=615d610946ca893197d29d6fe4fced29db4a65aafc06c6883617902cdf8b066c
OUT="$(cd "$(dirname "$0")/.." && pwd)/src-tauri/binaries/llama"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
curl -sSfL -o "$TMP/llama.tar.gz" \
  "https://github.com/ggml-org/llama.cpp/releases/download/$TAG/llama-$TAG-bin-macos-arm64.tar.gz"
echo "$SHA  $TMP/llama.tar.gz" | shasum -a 256 -c -
tar xzf "$TMP/llama.tar.gz" -C "$TMP"
mkdir -p "$OUT"
# Only what llama-server links against, under the names it asks for.
SRC="$TMP/llama-$TAG"
cp "$SRC/LICENSE" "$SRC/llama-server" "$OUT/"
todo="llama-server"
while [ -n "$todo" ]; do
  next=""
  for f in $todo; do
    for lib in $(otool -L "$OUT/$f" | sed -n 's|.*@rpath/\([^ ]*\).*|\1|p'); do
      [ -e "$OUT/$lib" ] && continue
      cp -L "$SRC/$lib" "$OUT/$lib"
      next="$next $lib"
    done
  done
  todo="$next"
done
echo "llama.cpp $TAG -> $OUT"
