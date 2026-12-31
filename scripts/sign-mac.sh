#!/usr/bin/env bash
# Signs a finished Mac download with Draftr's own key, so macOS keeps people's permissions after an update.
#
#   scripts/sign-mac.sh IN.dmg OUT.dmg [SHA-1 of the expected certificate]
#
# MAC_SIGN_CERTIFICATE holds the key file as base64, and MAC_SIGN_PASSWORD its password.
# Nothing from the download runs here, so nothing in it can read the key.
set -euo pipefail
umask 077
source "$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/mac-lib.sh"

fail() {
    echo "::error::$1" >&2
    exit 1
}

[[ $# -ge 2 ]] || fail "Usage: scripts/sign-mac.sh IN.dmg OUT.dmg [SHA-1 of the expected certificate]"
IN="$1"
OUT="$2"
[[ -f "$IN" ]] || fail "There is no $IN"
EXPECTED=""
if [[ $# -ge 3 ]]; then
    EXPECTED="$(tr -d '[:space:]' <<< "$3" | tr 'a-f' 'A-F')"
    [[ "$EXPECTED" =~ ^[0-9A-F]{40}$ ]] || fail "The expected certificate should be a SHA-1, not '$3'"
fi
[[ -n "${MAC_SIGN_CERTIFICATE:-}" && -n "${MAC_SIGN_PASSWORD:-}" ]] \
    || fail "MAC_SIGN_CERTIFICATE or MAC_SIGN_PASSWORD is missing, so this download can't be signed"

WORK="$(mktemp -d "${TMPDIR:-/tmp}/draftr-sign.XXXXXX")"
KEYCHAIN="$WORK/draftr.keychain-db"
BEFORE=()
while IFS= read -r line; do BEFORE+=("$line"); done \
    < <(security list-keychains -d user | sed -E 's/^[[:space:]]*"//; s/"$//')
cleanup() {
    [[ ! -d "$WORK/dmg/Draftr.app" ]] || hdiutil detach "$WORK/dmg" -force >/dev/null || true
    [[ ${#BEFORE[@]} -eq 0 ]] || security list-keychains -d user -s "${BEFORE[@]}" || true
    [[ ! -f "$KEYCHAIN" ]] || security delete-keychain "$KEYCHAIN" || true
    rm -rf "$WORK"
}
trap cleanup EXIT

# The key only ever sits in a keychain of its own, which is gone when this ends.
base64 -D <<< "$MAC_SIGN_CERTIFICATE" > "$WORK/key.p12" 2>/dev/null || fail "MAC_SIGN_CERTIFICATE isn't a key file"
LOCK="$(/usr/bin/openssl rand -hex 24)"
security create-keychain -p "$LOCK" "$KEYCHAIN"
security set-keychain-settings "$KEYCHAIN"
security unlock-keychain -p "$LOCK" "$KEYCHAIN"
security import "$WORK/key.p12" -k "$KEYCHAIN" -P "$MAC_SIGN_PASSWORD" -T /usr/bin/codesign >/dev/null 2>&1 \
    || fail "MAC_SIGN_PASSWORD doesn't open MAC_SIGN_CERTIFICATE"
rm -f "$WORK/key.p12"
unset MAC_SIGN_CERTIFICATE MAC_SIGN_PASSWORD
security set-key-partition-list -S apple-tool:,apple: -s -k "$LOCK" "$KEYCHAIN" >/dev/null
security list-keychains -d user -s "$KEYCHAIN" ${BEFORE[@]+"${BEFORE[@]}"}

FOUND="$(security find-identity -p codesigning "$KEYCHAIN" | awk '$2 ~ /^[0-9A-F]+$/ && length($2) == 40 { print $2 }' | sort -u)"
[[ "$FOUND" =~ ^[0-9A-F]{40}$ ]] || fail "MAC_SIGN_CERTIFICATE should hold one signing key"
[[ -z "$EXPECTED" || "$FOUND" == "$EXPECTED" ]] \
    || fail "This is another key ($FOUND) than the one people's permissions belong to ($EXPECTED)"

# Other people on the same Mac have to be able to read the app and its signature.
umask 022
mkdir "$WORK/dmg"
retry hdiutil attach "$IN" -nobrowse -readonly -mountpoint "$WORK/dmg" >/dev/null
ditto "$WORK/dmg/Draftr.app" "$WORK/Draftr.app"
hdiutil detach "$WORK/dmg" -force >/dev/null

sign_app "$WORK/Draftr.app" "$FOUND" "$KEYCHAIN"
codesign --verify --deep --strict "-R=$(signed_by "$FOUND")" "$WORK/Draftr.app"
make_dmg "$WORK/Draftr.app" "$OUT"
echo "Signed with certificate $FOUND"
if [[ -n "${GITHUB_OUTPUT:-}" ]]; then
    { echo "certificate=$FOUND"; echo "sha256=$(shasum -a 256 "$OUT" | cut -d' ' -f1)"; } >> "$GITHUB_OUTPUT"
fi
