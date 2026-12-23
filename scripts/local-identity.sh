#!/bin/sh
# Makes, once, what signs the builds made on this Mac: a certificate named
# "Aloud local", of your own, in your keychain. macOS knows an application by
# who signed it: without one, each build is another application to it, to be
# allowed again. It is worth nothing on another Mac.
#
#   sh scripts/local-identity.sh
#
# To be rid of it: security delete-identity -c "Aloud local"
set -eu

name="Aloud local"
keychain="${ALOUD_KEYCHAIN:-$(security login-keychain | sed 's/^ *"//; s/" *$//')}"
if security find-certificate -c "$name" "$keychain" > /dev/null 2>&1; then
    echo "\"$name\" is there already"
    exit 0
fi

umask 077
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cat > "$work/what.cnf" <<EOF
[req]
distinguished_name = who
x509_extensions = how
prompt = no
[who]
CN = $name
[how]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
EOF
# macOS's own: a newer one packs the key in a way its keychain can't read.
openssl=/usr/bin/openssl
once="$($openssl rand -hex 16)"
$openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -config "$work/what.cnf" \
    -keyout "$work/key.pem" -out "$work/certificate.pem" 2> /dev/null
$openssl pkcs12 -export -name "$name" -inkey "$work/key.pem" -in "$work/certificate.pem" \
    -out "$work/identity.p12" -passout "pass:$once"
security import "$work/identity.p12" -k "$keychain" -P "$once" -T /usr/bin/codesign > /dev/null
echo "made \"$name\": scripts/package-macos.sh signs with it from now on."
echo "The first time, macOS asks whether codesign may use it: choose Always Allow."
