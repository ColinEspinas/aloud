#!/bin/sh
# Makes the application and the disk image people download, on a Mac, from
# what `cargo build --release` left: dist/Aloud.app and
# dist/Aloud-macos-<arch>.dmg. The .zip beside it has the application alone: it
# is what those installed already update themselves from.
#
#   scripts/package-macos.sh
#
# It is signed for this machine only: opened on another Mac, macOS asks the
# user to allow it, until it is signed with an Apple Developer ID. It is
# signed by ALOUD_SIGN_AS, or by what scripts/local-identity.sh makes. By
# nobody without them: macOS then takes each build for another application, and
# forgets what the user allowed to the one before.
set -eu

root="$(cd "$(dirname "$0")/.." && pwd)"
program="${CARGO_TARGET_DIR:-$root/target}/release/aloud"
app="$root/dist/Aloud.app"
version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$root/Cargo.toml")"
if [ ! -x "$program" ]; then
    echo "missing $program: build first, with cargo build --release" >&2
    exit 1
fi

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$program" "$app/Contents/MacOS/aloud"
cp "$root/LICENSE" "$root/NOTICE" "$app/Contents/Resources/"
cp "$root/licenses/Apache-2.0.txt" "$app/Contents/Resources/LICENSE-Apache-2.0.txt"
# What makes the voices of a graphics card goes with it when it was built, with
# scripts/build-natural-macos.sh: without it they are not offered. Beside the
# program, where only programs may be: its licenses are with the others.
natural="$app/Contents/MacOS/natural/tts-server"
if [ -x "$root/dist/natural/tts-server" ]; then
    mkdir -p "$(dirname "$natural")"
    cp "$root/dist/natural/tts-server" "$natural"
    cp "$root/dist/natural/LICENSES.txt" "$app/Contents/Resources/LICENSES-natural.txt"
else
    echo "without the voices of a graphics card: dist/natural isn't built"
fi
# Its icon, in every size macOS shows it in.
icons="$(mktemp -d)/Aloud.iconset"
mkdir -p "$icons"
for side in 16 32 128 256 512; do
    sips -z $side $side "$root/assets/icon.png" --out "$icons/icon_${side}x$side.png" > /dev/null
    double=$((side * 2))
    sips -z $double $double "$root/assets/icon.png" --out "$icons/icon_${side}x$side@2x.png" > /dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/Aloud.icns"
rm -rf "$(dirname "$icons")"
# It is in the menu bar, and in the Dock only while one of its windows is
# opened: it says so itself then (LSUIElement).
# Without a word on the microphone, macOS ends an application that opens it.
# Before 14.2 it wouldn't start: what opens the microphone (cpal) asks the
# system for a call that isn't there (AudioHardwareCreateProcessTap).
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>Aloud</string>
    <key>CFBundleDisplayName</key>
    <string>Aloud</string>
    <key>CFBundleExecutable</key>
    <string>aloud</string>
    <key>CFBundleIconFile</key>
    <string>Aloud</string>
    <key>CFBundleIdentifier</key>
    <string>com.colinespinas.aloud</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleLocalizations</key>
    <array>
        <string>en</string>
        <string>fr</string>
    </array>
    <key>LSUIElement</key>
    <true/>
    <key>LSMinimumSystemVersion</key>
    <string>14.2</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSMicrophoneUsageDescription</key>
    <string>To hear what you say to your agent. The sound is understood on this Mac.</string>
    <key>NSAudioCaptureUsageDescription</key>
    <string>To leave out what your speakers play when you speak, and to write down what the others say when you ask for notes. The sound is understood on this Mac, and isn't kept.</string>
</dict>
</plist>
EOF
mkdir -p "$app/Contents/Resources/fr.lproj"
cat > "$app/Contents/Resources/fr.lproj/InfoPlist.strings" <<EOF
"NSMicrophoneUsageDescription" = "Pour entendre ce que vous dites à votre agent. Le son est compris sur ce Mac.";
"NSAudioCaptureUsageDescription" = "Pour ne pas prendre ce que jouent vos haut-parleurs pour vos paroles, et pour écrire ce que disent les autres quand vous demandez des notes. Le son est compris sur ce Mac et n'est pas gardé.";
EOF
plutil -lint "$app/Contents/Info.plist"
signs="${ALOUD_SIGN_AS:-}"
if [ -z "$signs" ] && security find-identity -p codesigning | grep -q '"Aloud local"'; then
    signs="Aloud local"
fi
# From the inside out: the application is signed with what is in it.
if [ -f "$natural" ]; then
    codesign --force --sign "${signs:--}" --identifier com.colinespinas.aloud.natural "$natural"
fi
codesign --force --sign "${signs:--}" "$app"
codesign --verify --strict "$app"
if [ -n "$signs" ]; then
    echo "signed by $signs"
else
    echo "signed by nobody: what is allowed to this build is asked again for the next one" \
        "(sh scripts/local-identity.sh, once, to change that)"
fi

# What the disk image shows when it is opened.
image="$root/dist/Aloud-macos-$(uname -m).dmg"
staging="$(mktemp -d)"
trap 'rm -rf "$staging"' EXIT
cp -R "$app" "$staging/"
ln -s /Applications "$staging/Applications"
rm -f "$image"
# The system is sometimes still busy with the folder it is asked to pack.
attempt=1
until hdiutil create -volname "Aloud" -srcfolder "$staging" -ov -format UDZO "$image" > /dev/null; do
    if [ "$attempt" -ge 4 ]; then
        echo "the disk image could not be made" >&2
        exit 1
    fi
    attempt=$((attempt + 1))
    sleep 5
done
ditto -c -k --keepParent "$app" "${image%.dmg}.zip"
echo "made $image ($(du -sh "$image" | cut -f1)), and its .zip"
