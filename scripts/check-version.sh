#!/bin/sh
# Fails unless the tag a release is made from names the version the
# application is built with, the workspace's in Cargo.toml.
#
#   scripts/check-version.sh v0.1.0
set -eu

tag="$1"
root="$(cd "$(dirname "$0")/.." && pwd)"
built="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$root/Cargo.toml")"

if [ "$tag" != "v$built" ]; then
    echo "the tag $tag does not name the version in Cargo.toml, $built" >&2
    exit 1
fi
echo "releasing version $built"
