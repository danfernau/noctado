#!/bin/sh
# Builds Noctado and replaces the installed app. For the developer's own Mac only:
# the signature carries the Apple ID address, so do not hand this build to others.
set -eu
cd "$(dirname "$0")/.."
APP="${1:-/Applications}/Noctado.app"
# Its name until December 2026. Must not run next to Noctado, both would remind.
FORMER="${1:-/Applications}/Nox.app"
NEW="$APP.new"
OLD="$APP.old"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
[ -x src-tauri/binaries/llama/llama-server ] || scripts/fetch-llama.sh

# A real certificate keeps the app's identity across builds, so macOS remembers permissions.
ID="$(scripts/identity.sh "Apple Development")"
[ -n "$ID" ] || { ID=-; echo "No valid Apple Development certificate: macOS will ask for permissions again after the update."; }
pnpm install --frozen-lockfile --silent
pnpm tauri build --ci --bundles app \
  --config "{\"bundle\":{\"macOS\":{\"signingIdentity\":\"$ID\"}}}"
BUILT=src-tauri/target/release/bundle/macos/Noctado.app
codesign --verify --deep --strict "$BUILT"
# Trial run: if macOS refuses the new build, the installed app stays.
if ! "$BUILT/Contents/MacOS/noctado" --version ||
  ! "$BUILT/Contents/Resources/llama/llama-server" --version >/dev/null 2>&1; then
  echo "macOS does not start the new version. The installed one stays as it is." >&2
  exit 1
fi

# Copy first: until here, and if the copy fails, the installed app is untouched.
rm -rf "$NEW" "$OLD"
ditto "$BUILT" "$NEW"
running() { pgrep -f "^($APP/Contents/MacOS/noctado|$FORMER/Contents/MacOS/nox)" || true; }
for pid in $(running); do kill "$pid"; done
n=0
while [ -n "$(running)" ]; do
  n=$((n + 1))
  if [ "$n" -gt 50 ]; then
    rm -rf "$NEW"
    echo "Noctado does not quit. Please quit it yourself and try again." >&2
    exit 1
  fi
  sleep 0.2
done
if [ -e "$APP" ]; then mv "$APP" "$OLD"; fi
mv "$NEW" "$APP"
rm -rf "$OLD"
open "$APP"
echo "Noctado is updated and running."
[ ! -e "$FORMER" ] || echo "The old Nox.app is still in Applications. Once Noctado runs as it should, it can go to the bin."
