#!/bin/sh
# Builds the program that makes the voices of a graphics card, qwentts.cpp,
# into dist/natural, for the Macs with a chip of Apple's: it runs on Metal, and
# needs nothing but what comes with macOS. It is the version that
# build-natural.cmd builds for Windows, which names it.
#
# Needs git, CMake and Xcode's command line tools.
#
#   sh scripts/build-natural-macos.sh [<folder to build in>]
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
work="${1:-$root/target/natural}"
version="$(sed -n 's/^set VERSION=\([0-9a-f]\{40\}\).*/\1/p' "$root/scripts/build-natural.cmd")"
if [ -z "$version" ]; then
    echo "no version in scripts/build-natural.cmd" >&2
    exit 1
fi
if [ "$(uname -s) $(uname -m)" != "Darwin arm64" ]; then
    echo "only for a Mac with a chip of Apple's" >&2
    exit 1
fi

source="$work/source"
if [ ! -d "$source" ]; then
    git clone --quiet --filter=blob:none --no-checkout \
        https://github.com/ServeurpersoCom/qwentts.cpp "$source"
fi
# Named by what is in it: nothing else can come under that name.
git -C "$source" checkout --quiet "$version" ||
    { git -C "$source" fetch --quiet && git -C "$source" checkout --quiet "$version"; }
git -C "$source" submodule --quiet update --init --recursive --depth 1

# Not for the chip it is built on alone, nor with what only this Mac has.
cmake -S "$source" -B "$work/build" -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=14.2 \
    -DBUILD_SHARED_LIBS=OFF -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON \
    -DGGML_VULKAN=OFF -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF -DGGML_CCACHE=OFF
cmake --build "$work/build" --config Release --target tts-server --parallel "$(sysctl -n hw.ncpu)"

built="$work/build/tts-server"
others="$(otool -L "$built" | tail -n +2 | awk '{ print $1 }' |
    grep -vE '^(/System/Library|/usr/lib)/' || true)"
if [ -n "$others" ]; then
    echo "it needs what other Macs don't have: $others" >&2
    exit 1
fi
if ! "$built" 2>&1 | grep -q '^Usage:'; then
    echo "it doesn't start" >&2
    exit 1
fi

# The licenses of what it is made with, taken from its sources, whole: each
# asks to go with its copies. As natural-licenses.ps1 does.
license() {
    if ! grep -q 'Copyright (c)' "$2" || ! tr '\n' ' ' < "$2" | grep -q 'WITHOUT WARRANTY OF ANY KIND'; then
        echo "no license found for $1" >&2
        exit 1
    fi
    printf '%s\n%s\n' "$1" "$(echo "$1" | sed 's/./-/g')"
    cat "$2"
}
to="$root/dist/natural"
mkdir -p "$to"
# yyjson has its own in the first comment of its header.
yyjson="$work/yyjson-license.txt"
sed -n '/Copyright (c)/,/SOFTWARE\.$/p' "$source/vendor/yyjson/yyjson.h" |
    awk '{ sub(/^ /, ""); print } /SOFTWARE\.$/ { exit }' > "$yyjson"
{
    license qwentts.cpp "$source/LICENSE"
    echo
    license ggml "$source/ggml/LICENSE"
    echo
    license cpp-httplib "$source/vendor/cpp-httplib/LICENSE"
    echo
    license yyjson "$yyjson"
} > "$to/LICENSES.txt"
cp "$built" "$to/tts-server"
echo "built $to/tts-server ($(du -h "$to/tts-server" | cut -f1 | tr -d ' '))"
