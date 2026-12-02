#!/usr/bin/env bash
set -euo pipefail

CERT_NAME="Draftr Local Signer"
KEYCHAIN="$HOME/Library/Keychains/login.keychain-db"

if security find-identity -v -p codesigning "$KEYCHAIN" | grep -Fq "\"$CERT_NAME\""; then
    echo "Personal signing certificate '$CERT_NAME' is already installed and trusted in $KEYCHAIN."
    exit 0
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

cat > "$TMP_DIR/cert.cnf" <<'EOF'
[ req ]
default_bits       = 2048
distinguished_name = req_dn
x509_extensions    = codesign_ext
prompt             = no

[ req_dn ]
CN = Draftr Local Signer
O  = Draftr Personal Build

[ codesign_ext ]
basicConstraints = critical, CA:FALSE
keyUsage         = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
EOF

openssl req -x509 -newkey rsa:2048 -nodes \
    -keyout "$TMP_DIR/key.pem" \
    -out "$TMP_DIR/cert.pem" \
    -days 3650 \
    -config "$TMP_DIR/cert.cnf"

openssl x509 -outform der -in "$TMP_DIR/cert.pem" -out "$TMP_DIR/cert.cer"
openssl pkcs12 -export \
    -inkey "$TMP_DIR/key.pem" \
    -in "$TMP_DIR/cert.pem" \
    -out "$TMP_DIR/cert.p12" \
    -passout pass:draftr-local

security import "$TMP_DIR/cert.p12" -k "$KEYCHAIN" -P draftr-local -T /usr/bin/codesign
security add-trusted-cert -p codeSign -k "$KEYCHAIN" "$TMP_DIR/cert.cer"

echo ""
echo "Installed '$CERT_NAME' into your login keychain."
echo "Note: macOS may ask for your login password once to trust the certificate for Code Signing."
security find-identity -v -p codesigning "$KEYCHAIN" | grep -F "$CERT_NAME" || true
