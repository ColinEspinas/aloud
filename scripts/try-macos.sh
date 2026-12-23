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

# All that it shows, one thing after the other, over the desktop.
if cargo build --release -p aloud --features pictures,gpui_platform/test-support \
    > trial/looks-build.txt 2>&1; then
    mkdir -p trial/looks
    ALOUD_LOG=debug target/release/aloud --live 20 > trial/looks.txt 2>&1 &
    looks=$!
    # What it is doing, for when it stops on the way.
    (sleep 6; sample "$looks" 1 -file trial/looks-sample-1.txt; sleep 5; sample "$looks" 1 -file trial/looks-sample-2.txt) > /dev/null 2>&1 &
    at=0
    while kill -0 "$looks" 2> /dev/null && [ "$at" -lt 60 ]; do
        at=$((at + 1))
        screencapture -x -t jpg "trial/looks/$(printf %02d "$at").jpg"
        sleep 0.3
    done
    kill "$looks" 2> /dev/null
    # And with nothing else asked of the computer, which photographs slow.
    for again in 1 2 3; do
        ALOUD_LOG=debug target/release/aloud --live 12 > "trial/looks-again-$again.txt" 2>&1 &
        looks=$!
        sleep 9
        screencapture -x -t jpg "trial/looks-again-$again.jpg"
        sleep 6
        kill "$looks" 2> /dev/null && echo "it had to be stopped" >> "trial/looks-again-$again.txt"
    done
    echo "held up, photographed: $(grep -c 'held up' trial/looks.txt)"
    grep -h -c 'held up' trial/looks-again-*.txt
else
    tail -20 trial/looks-build.txt
fi

for picture in trial/*.bmp; do
    [ -e "$picture" ] || continue
    sips -s format png "$picture" --out "${picture%.bmp}.png" > /dev/null && rm "$picture"
done
exit "$worked"
