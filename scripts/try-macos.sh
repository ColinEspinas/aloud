#!/bin/sh
# Tries the application on the screen of a Mac nobody is at, such as the one
# that builds it: it takes the pointer and the keyboard. What it says and the
# pictures of the screen are left in the folder `trial`.
#
#   sh scripts/try-macos.sh
set -u

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
mkdir -p trial
sw_vers > trial/system.txt

ALOUD_LOG=debug cargo run --release -p screen --example mac -- trial > trial/screen.txt 2>&1
worked=$?
cat trial/screen.txt

# The windows of the application: what it asks at its first start, then the
# pill. It has neither a microphone nor speakers here.
program="$root/dist/Aloud.app/Contents/MacOS/aloud"
profile="$(mktemp -d)"
ALOUD_LOG=debug "$program" --profile "$profile" > trial/first.txt 2>&1 &
first=$!
sleep 8
screencapture -x trial/first.png
kill "$first" 2> /dev/null
sleep 1
ALOUD_LOG=debug "$program" --silent --profile "$profile" > trial/pill.txt 2>&1 &
pill=$!
sleep 12
screencapture -x trial/pill.png
kill "$pill" 2> /dev/null

for picture in trial/*.bmp; do
    [ -e "$picture" ] || continue
    sips -s format png "$picture" --out "${picture%.bmp}.png" > /dev/null && rm "$picture"
done
exit "$worked"
