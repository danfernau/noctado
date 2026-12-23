#!/bin/sh
# Prints the SHA-1 of the first usable signing certificate of a kind, or nothing.
# Apple keeps replaced certificates in the keychain but revokes them, and macOS treats
# anything signed with a revoked one as malware. verify-cert exits 0 either way.
set -eu
PEM="$(mktemp)"
trap 'rm -f "$PEM"' EXIT
for hash in $(security find-identity -v -p codesigning | awk -v k="\"$1" 'index($0, k) { print $2 }'); do
  security find-certificate -a -Z -p -c "$1" |
    awk -v h="$hash" '/^SHA-1 hash:/ { on = ($3 == h) } on && /^-----BEGIN/,/^-----END/' > "$PEM"
  if security verify-cert -c "$PEM" -p codeSign -R ocsp 2>&1 | grep -q "verification successful"; then
    echo "$hash"
    exit 0
  fi
done
