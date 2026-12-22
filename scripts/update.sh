#!/bin/sh
# Builds Nox and replaces the installed app. For the developer's own Mac only:
# the signature carries the Apple ID address, so do not hand this build to others.
set -eu
cd "$(dirname "$0")/.."
APP="${1:-/Applications}/Nox.app"
NEW="$APP.new"
OLD="$APP.old"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
[ -x src-tauri/binaries/llama/llama-server ] || scripts/fetch-llama.sh

# A real certificate keeps the app's identity across builds, so macOS remembers permissions.
# Apple keeps replaced certificates in the keychain but revokes them, and macOS treats
# anything signed with a revoked one as malware. verify-cert exits 0 either way.
PEM="$(mktemp)"
trap 'rm -f "$PEM"' EXIT
ID=-
for hash in $(security find-identity -v -p codesigning | awk '/"Apple Development/ { print $2 }'); do
  security find-certificate -a -Z -p -c "Apple Development" |
    awk -v h="$hash" '/^SHA-1 hash:/ { on = ($3 == h) } on && /^-----BEGIN/,/^-----END/' > "$PEM"
  if security verify-cert -c "$PEM" -p codeSign -R ocsp 2>&1 | grep -q "verification successful"; then
    ID="$hash"
    break
  fi
done
[ "$ID" != - ] || echo "Kein gültiges Apple-Development-Zertifikat: macOS fragt nach dem Update neu nach Erlaubnissen."
pnpm install --frozen-lockfile --silent
pnpm tauri build --ci --bundles app \
  --config "{\"bundle\":{\"macOS\":{\"signingIdentity\":\"$ID\"}}}"
BUILT=src-tauri/target/release/bundle/macos/Nox.app
codesign --verify --deep --strict "$BUILT"
# Trial run: if macOS refuses the new build, the installed app stays.
if ! "$BUILT/Contents/MacOS/nox" --version ||
  ! "$BUILT/Contents/Resources/llama/llama-server" --version >/dev/null 2>&1; then
  echo "macOS startet die neue Version nicht. Die installierte bleibt unverändert." >&2
  exit 1
fi

# Copy first: until here, and if the copy fails, the installed app is untouched.
rm -rf "$NEW" "$OLD"
ditto "$BUILT" "$NEW"
running() { pgrep -f "^$APP/Contents/MacOS/nox" || true; }
for pid in $(running); do kill "$pid"; done
n=0
while [ -n "$(running)" ]; do
  n=$((n + 1))
  if [ "$n" -gt 50 ]; then
    rm -rf "$NEW"
    echo "Nox lässt sich nicht beenden. Bitte selbst beenden und noch einmal starten." >&2
    exit 1
  fi
  sleep 0.2
done
if [ -e "$APP" ]; then mv "$APP" "$OLD"; fi
mv "$NEW" "$APP"
rm -rf "$OLD"
open "$APP"
echo "Nox ist aktualisiert und gestartet."
