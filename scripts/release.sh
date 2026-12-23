#!/bin/sh
# Builds a Noctado that others can install and that updates itself. Uploads nothing.
# --trial: the same without Apple's approval, signed with the developer's own certificate.
set -eu
cd "$(dirname "$0")/.."
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
CONF="${NOCTADO_RELEASE_CONF:-src-tauri/tauri.release.conf.json}"
TRIAL=
[ "${1:-}" != --trial ] || TRIAL=1
missing=
need() { missing="$missing
- $1"; }

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' src-tauri/Cargo.toml | head -1)"
URL="$(node -p 'JSON.parse(require("fs").readFileSync(process.argv[1])).plugins.updater.endpoints[0] ?? ""' "$CONF")"
PUBKEY="$(node -p 'JSON.parse(require("fs").readFileSync(process.argv[1])).plugins.updater.pubkey' "$CONF")"
export TAURI_SIGNING_PRIVATE_KEY="${TAURI_SIGNING_PRIVATE_KEY:-$HOME/.tauri/noctado.key}"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${TAURI_SIGNING_PRIVATE_KEY_PASSWORD-}"

[ -n "$URL" ] || need "Update-Adresse in $CONF (endpoints), z. B. https://github.com/NAME/noctado/releases/latest/download/latest.json"
[ -n "$PUBKEY" ] || need "Öffentlicher Update-Schlüssel in $CONF (pubkey). Erzeugen: pnpm tauri signer generate -w ~/.tauri/noctado.key"
case "$TAURI_SIGNING_PRIVATE_KEY" in
  /*) [ -f "$TAURI_SIGNING_PRIVATE_KEY" ] || need "Privater Update-Schlüssel: $TAURI_SIGNING_PRIVATE_KEY" ;;
esac
KIND="Developer ID Application"
[ -z "$TRIAL" ] || KIND="Apple Development"
APPLE_SIGNING_IDENTITY="$(scripts/identity.sh "$KIND")"
export APPLE_SIGNING_IDENTITY
[ -n "$APPLE_SIGNING_IDENTITY" ] || need "Gültiges Zertifikat „${KIND}“ im Schlüsselbund"
if [ -n "$TRIAL" ]; then
  unset APPLE_API_ISSUER APPLE_API_KEY APPLE_API_KEY_PATH APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID
else
  for v in APPLE_API_ISSUER APPLE_API_KEY APPLE_API_KEY_PATH; do
    eval "[ -n \"\${$v:-}\" ]" || need "Umgebungsvariable $v (App Store Connect → Benutzer und Zugriff → Integrationen)"
  done
  [ -z "$(git status --porcelain)" ] || need "Alles committet"
  ! git rev-parse -q --verify "refs/tags/v$VERSION" >/dev/null || need "Neue Versionsnummer in src-tauri/Cargo.toml, v$VERSION gibt es schon"
fi
if [ -n "$missing" ]; then
  echo "Für ein Release fehlt noch:$missing" >&2
  exit 1
fi

[ -x src-tauri/binaries/llama/llama-server ] || scripts/fetch-llama.sh
pnpm install --frozen-lockfile --silent
if [ -z "$TRIAL" ]; then
  pnpm test
  (cd src-tauri && cargo test)
fi
OUT=src-tauri/target/release/bundle
rm -rf "$OUT/macos"
pnpm tauri build --ci --bundles app --config "$CONF"

APP="$OUT/macos/Noctado.app"
codesign --verify --deep --strict "$APP"
find "$APP" -type f | while read -r f; do
  file -b "$f" | grep -q Mach-O || continue
  # Whole output first: with grep -q in the pipe codesign could die of a closed pipe.
  info="$(codesign -dvv "$f" 2>&1)"
  case "$info" in
    *"(runtime)"*"Authority=$KIND"*) ;;
    *) echo "Nicht richtig signiert: $f" >&2; exit 1 ;;
  esac
done
"$APP/Contents/MacOS/noctado" --version
"$APP/Contents/Resources/llama/llama-server" --version >/dev/null 2>&1 || {
  echo "Das Sprachmodell-Programm startet nicht." >&2
  exit 1
}
REL="src-tauri/target/release/noctado-$VERSION"
TAR="Noctado_${VERSION}_aarch64.app.tar.gz"
DMG="$REL/Noctado_${VERSION}_aarch64.dmg"
rm -rf "$REL"
mkdir -p "$REL/image"
# Not Tauri's own disk image: it has Finder arrange the window and often fails to eject it.
ditto "$APP" "$REL/image/Noctado.app"
ln -s /Applications "$REL/image/Applications"
hdiutil create -quiet -volname Noctado -srcfolder "$REL/image" -format UDZO "$DMG"
rm -rf "$REL/image"
codesign --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$DMG"
if [ -z "$TRIAL" ]; then
  # Tauri has the app approved, but not the disk image people download.
  xcrun notarytool submit "$DMG" --wait \
    --key "$APPLE_API_KEY_PATH" --key-id "$APPLE_API_KEY" --issuer "$APPLE_API_ISSUER"
  xcrun stapler staple "$DMG"
  xcrun stapler validate "$APP"
  spctl --assess --type execute "$APP"
  spctl --assess --type open --context context:primary-signature "$DMG"
fi

cp "$APP.tar.gz" "$REL/$TAR"
# GitHub keeps every release at its own address; only latest.json is asked for as "latest".
BASE="$(printf %s "${URL%/*}" | sed "s|/releases/latest/download$|/releases/download/v$VERSION|")"
node -e '
  const [version, url, sig, out] = process.argv.slice(1);
  const fs = require("fs");
  const signature = fs.readFileSync(sig, "utf8").trim();
  const release = { version, pub_date: new Date().toISOString(), platforms: { "darwin-aarch64": { signature, url } } };
  fs.writeFileSync(out, JSON.stringify(release, null, 2) + "\n");
' "$VERSION" "$BASE/$TAR" "$APP.tar.gz.sig" "$REL/latest.json"

echo "Fertig: $REL"
if [ -n "$TRIAL" ]; then
  echo "Nur ein Probelauf, nicht weitergeben: Die Signatur enthält deine Apple-ID-Adresse."
else
  echo "Veröffentlichen: git tag v$VERSION && git push origin v$VERSION && gh release create v$VERSION --verify-tag $REL/*"
fi
