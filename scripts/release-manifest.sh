#!/bin/sh
# Writes what a release says of itself, aloud-release.json, and signs it:
# aloud-release.json.sig beside it. The application reads it to update itself,
# and follows it only when it is signed with the key whose public half is built
# in (RELEASE_KEY, in crates/app/src/updating.rs).
#
#   UPDATE_SIGNING_KEY="<PEM of the Ed25519 private key>" \
#     scripts/release-manifest.sh <tag> <repository> <folder>
#
# <folder> holds what is fetched to update: Aloud-windows-x64.zip and
# Aloud-macos-arm64.zip.
set -eu

tag="$1"
repository="$2"
folder="$3"
root="$(cd "$(dirname "$0")/.." && pwd)"

if [ -z "${UPDATE_SIGNING_KEY:-}" ]; then
    echo "UPDATE_SIGNING_KEY isn't set: the release can't be signed" >&2
    exit 1
fi
umask 077
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
key="$work/key.pem"
printf '%s\n' "$UPDATE_SIGNING_KEY" > "$key"

# Signed with another key, the release would be refused by all there are.
expected="$(sed -n '/^const RELEASE_KEY/,/^];/p' "$root/crates/app/src/updating.rs" |
    grep -o '0x[0-9a-f][0-9a-f]' | sed 's/0x//' | tr -d '\n')"
actual="$(openssl pkey -in "$key" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n')"
if [ "${#expected}" -ne 64 ] || [ "$expected" != "$actual" ]; then
    echo "the signing key isn't the one the application has built in" >&2
    exit 1
fi

entry() {
    file="$folder/$1"
    if [ ! -f "$file" ]; then
        echo "missing $file" >&2
        exit 1
    fi
    printf '    "%s": { "url": "https://github.com/%s/releases/download/%s/%s", "size": %s, "sha256": "%s" }' \
        "$2" "$repository" "$tag" "$1" "$(wc -c < "$file" | tr -d ' ')" "$(sha256sum "$file" | cut -d ' ' -f 1 | tr -d '\\')"
}
manifest="$folder/aloud-release.json"
windows="$(entry Aloud-windows-x64.zip windows-x64)"
macos="$(entry Aloud-macos-arm64.zip macos-arm64)"
cat > "$manifest" <<EOF
{
  "version": "${tag#v}",
  "notes": "https://github.com/$repository/releases/tag/$tag",
  "packages": {
$windows,
$macos
  }
}
EOF

openssl pkeyutl -sign -inkey "$key" -rawin -in "$manifest" -out "$manifest.sig"
# What was signed is checked as the application will.
openssl pkey -in "$key" -pubout -out "$work/public.pem"
openssl pkeyutl -verify -pubin -inkey "$work/public.pem" -rawin -in "$manifest" -sigfile "$manifest.sig" > /dev/null
echo "wrote and signed $manifest"
cat "$manifest"
