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
# What it costs when nobody talks to it.
sleep 3
top -l 3 -s 5 -pid "$pill" -stats pid,cpu,mem,idlew,power,threads > trial/rest.txt 2>&1
footprint "$pill" >> trial/rest.txt 2>&1
kill "$pill" 2> /dev/null
echo "at rest:"; grep "^ *$pill " trial/rest.txt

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
    # And with nothing else asked of the computer: photographs keep macOS from
    # putting it to sleep. The last two let it.
    for again in 1 2 3 4 5 6 naps-1 naps-2; do
        said="trial/looks-again-$again.txt"
        case "$again" in naps*) export ALOUD_NAPS=1 ;; esac
        ALOUD_LOG=debug target/release/aloud --live 12 > "$said" 2>&1 &
        looks=$!
        sleep 9.5
        screencapture -x -t jpg "trial/looks-again-$again.jpg"
        sleep 6
        kill "$looks" 2> /dev/null && echo "it had to be stopped" >> "$said"
        echo "again, $again: $(grep -c ' step ' "$said") steps, held up $(grep -c 'held up' "$said") times"
    done
    unset ALOUD_NAPS
    echo "photographed: $(grep -c ' step ' trial/looks.txt) steps, held up $(grep -c 'held up' trial/looks.txt) times"
else
    tail -20 trial/looks-build.txt
fi

for picture in trial/*.bmp; do
    [ -e "$picture" ] || continue
    sips -s format png "$picture" --out "${picture%.bmp}.png" > /dev/null && rm "$picture"
done
exit "$worked"
