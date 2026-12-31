#!/usr/bin/env bash
# Makes the key that signs Draftr's Mac downloads, on your own Mac. It sends nothing anywhere.
#
#   scripts/make-mac-signing-key.sh [FOLDER]
#
# With a folder it only makes the files. Without one it uses ~/Draftr-signing-key and also copies
# both values for you, one after the other, to paste into GitHub's secrets.
set -euo pipefail
umask 077

folder="${1:-$HOME/Draftr-signing-key}"
if [[ -e "$folder" ]]; then
    echo "STOPPED: $folder is already there, and it may hold your key. Nothing was changed." >&2
    exit 1
fi
openssl=/usr/bin/openssl
[[ -x "$openssl" ]] || openssl=openssl
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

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

mkdir "$folder"
cp "$work/key.p12" "$folder/Draftr-signing-key.p12"
printf '%s' "$DRAFTR_KEY_PASSWORD" > "$folder/password.txt"
fingerprint="$("$openssl" x509 -in "$work/cert.pem" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')"

if [[ $# -eq 0 ]]; then
    base64 < "$folder/Draftr-signing-key.p12" | tr -d '\n' | pbcopy
    printf '\n1 of 2: the value for MAC_SIGN_CERTIFICATE is copied. Paste it into GitHub and save it.\n'
    read -r -p "Then press Return here. " < /dev/tty
    printf '%s' "$DRAFTR_KEY_PASSWORD" | pbcopy
    printf '\n2 of 2: the value for MAC_SIGN_PASSWORD is copied. Paste it into GitHub and save it.\n'
    read -r -p "Then press Return here. " < /dev/tty
    pbcopy < /dev/null
    printf '\nNow keep a copy of both files in your password manager. They are in:\n%s\n' "$folder"
fi
echo "DONE: the key is ready. Its public number, which is not secret, is $fingerprint"
