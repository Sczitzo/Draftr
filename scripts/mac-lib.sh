# Shared by build-mac.sh and sign-mac.sh.

# hdiutil sometimes fails for a moment. attach() in tools/macos/try_packaged_app.py waits and says the same.
retry() {
    local try pause waited=0
    for try in 1 2 3 4; do
        "$@" && return 0
        [[ "$try" != 4 ]] || break
        pause=$((try * 3))
        waited=$((waited + pause))
        echo "${*:1:2}: try $try of 4 failed, trying again in $pause seconds ($waited in all)" >&2
        sleep "$pause"
    done
    echo "${*:1:2}: gave up after 4 tries and $waited seconds of waiting" >&2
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
# Now and then a helper of "hdiutil create" hangs and keeps the new image open. Opening that file then fails
# with "Resource temporarily unavailable" for as long as the helper lives, so OUT.dmg is a copy it never saw.
make_dmg() {
    local work status=0
    work="$(mktemp -d "${TMPDIR:-/tmp}/draftr-dmg.XXXXXX")"
    rm -f "$2"
    mkdir "$work/image" && chmod 755 "$work/image" \
        && ditto "$1" "$work/image/Draftr.app" \
        && ln -s /Applications "$work/image/Applications" \
        && retry hdiutil create -volname "Draftr" -srcfolder "$work/image" -ov -format UDZO "$work/Draftr.dmg" >/dev/null \
        && cp "$work/Draftr.dmg" "$2" \
        || { rm -f "$2"; status=1; }
    rm -rf "$work"
    return "$status"
}
