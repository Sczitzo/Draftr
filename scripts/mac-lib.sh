# Shared by build-mac.sh and sign-mac.sh.

# hdiutil sometimes says "Resource temporarily unavailable" for a moment.
retry() {
    local attempt
    for attempt in 1 2 3 4; do
        "$@" && return 0
        [[ "$attempt" == 4 ]] || sleep $((attempt * 3))
    done
    return 1
}

# The rule by which macOS recognises the app that somebody gave a permission to. It names the exact
# certificate, because anybody can make another certificate with the same name.
signed_by() {
    echo "identifier \"com.sczitzo.draftr\" and certificate leaf = H\"$1\""
}

# sign_app APP CERTIFICATE [KEYCHAIN]
# CERTIFICATE is the SHA-1 of a certificate, or "-" for none. Without one, every build is a new app to macOS.
sign_app() {
    local app="$1" certificate="$2" keychain="${3:-}" program
    local how=(--force --sign "$certificate")
    if [[ -n "$keychain" ]]; then how+=(--keychain "$keychain"); fi
    for program in "$app"/Contents/Helpers/*; do
        codesign "${how[@]}" "$program"
    done
    if [[ "$certificate" != "-" ]]; then how+=("-r=designated => $(signed_by "$certificate")"); fi
    codesign "${how[@]}" "$app"
}

# make_dmg APP OUT.dmg
make_dmg() {
    local stage
    stage="$(mktemp -d "${TMPDIR:-/tmp}/draftr-dmg.XXXXXX")"
    chmod 755 "$stage"
    ditto "$1" "$stage/Draftr.app"
    ln -s /Applications "$stage/Applications"
    retry hdiutil create -volname "Draftr" -srcfolder "$stage" -ov -format UDZO "$2" >/dev/null
    rm -rf "$stage"
}
