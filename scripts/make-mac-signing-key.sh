#!/usr/bin/env bash
# Makes the key that signs Draftr's Mac downloads, on your own Mac. It sends nothing anywhere.
#
#   scripts/make-mac-signing-key.sh [FOLDER]
#
# With a folder it only makes the files. Without one it uses ~/Draftr-signing-key and also copies
# both values for you, one after the other, to paste into GitHub's secrets. Run it again to copy
# them again: it never replaces a key.
set -euo pipefail
umask 077

folder="${1:-$HOME/Draftr-signing-key}"
certificate="$folder/MAC_SIGN_CERTIFICATE.txt"
password="$folder/MAC_SIGN_PASSWORD.txt"
openssl=/usr/bin/openssl
[[ -x "$openssl" ]] || openssl=openssl
work="$(mktemp -d "${TMPDIR:-/tmp}/draftr-key.XXXXXX")"
copied=no
cleanup() {
    trap '' INT TERM HUP
    rm -rf "$work"
    if [[ "$copied" == yes ]]; then pbcopy < /dev/null; fi
}
trap cleanup EXIT
trap 'exit 1' INT TERM HUP

make_key() {
    cat > "$work/key.cnf" <<'CNF'
[req]
distinguished_name = name
x509_extensions = use
prompt = no
[name]
CN = Draftr
[use]
basicConstraints = critical, CA:FALSE
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
CNF
    DRAFTR_KEY_PASSWORD="$("$openssl" rand -hex 32)"
    export DRAFTR_KEY_PASSWORD
    "$openssl" req -x509 -newkey rsa:3072 -sha256 -days 7300 -config "$work/key.cnf" \
        -keyout "$work/key.pem" -out "$work/cert.pem" -passout env:DRAFTR_KEY_PASSWORD 2>/dev/null
    # The older ciphers are the ones that every macOS can open. The long random password protects the file.
    "$openssl" pkcs12 -export -name Draftr -inkey "$work/key.pem" -in "$work/cert.pem" -out "$work/key.p12" \
        -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1 \
        -passin env:DRAFTR_KEY_PASSWORD -passout env:DRAFTR_KEY_PASSWORD
    # The folder only appears once both files are complete.
    mkdir "$work/done"
    base64 < "$work/key.p12" | tr -d '\n' > "$work/done/MAC_SIGN_CERTIFICATE.txt"
    printf '%s' "$DRAFTR_KEY_PASSWORD" > "$work/done/MAC_SIGN_PASSWORD.txt"
    mv "$work/done" "$folder"
}

# copy_for_github NUMBER FILE
copy_for_github() {
    # Forget a Return that was pressed too early, or that came along with the pasted command.
    while read -r -t 1 < /dev/tty; do :; done
    copied=yes
    pbcopy < "$2"
    printf '\n%s of 2: the value for %s is copied. Paste it into GitHub and save it.\n' "$1" "$(basename "$2" .txt)"
    read -r -p "Then press Return here. " < /dev/tty
}

if [[ ! -e "$folder" ]]; then
    make_key
elif [[ $# -eq 0 && -s "$certificate" && -s "$password" ]]; then
    echo "Your key is already in $folder, so this copies the same one again."
else
    echo "STOPPED: $folder is already there. Nothing was changed." >&2
    exit 1
fi
DRAFTR_KEY_PASSWORD="$(< "$password")"
export DRAFTR_KEY_PASSWORD
"$openssl" base64 -d -A -in "$certificate" -out "$work/check.p12"
number="$("$openssl" pkcs12 -in "$work/check.p12" -nokeys -passin env:DRAFTR_KEY_PASSWORD 2>/dev/null \
    | "$openssl" x509 -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')"
# Gone before this waits for anybody, because closing the window can skip the clean-up.
rm -rf "$work"

if [[ $# -eq 0 ]]; then
    copy_for_github 1 "$certificate"
    copy_for_github 2 "$password"
    printf '\nNow save the text of both files in your password manager. They are in:\n%s\n' "$folder"
    printf 'Delete that folder once a signed Draftr works on your Mac.\n'
fi
echo "DONE: the key is ready. Its public number, which is not secret, is $number"
