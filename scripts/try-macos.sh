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
# As the user starts it, and not as a part of what runs this.
open -n --env ALOUD_LOG=debug --stdout "$root/trial/pill.txt" --stderr "$root/trial/pill.txt" \
    "$root/dist/Aloud.app" --args --silent --profile "$profile"
sleep 1
pill="$(pgrep -f -- "--silent --profile $profile" | head -1)"
sleep 12
screencapture -x trial/pill.png
# What it costs when nobody talks to it.
sleep 3
top -l 3 -s 5 -pid "$pill" -stats pid,cpu,mem,idlew,power,threads > trial/rest.txt 2>&1
footprint "$pill" >> trial/rest.txt 2>&1
sudo -n taskinfo "$pill" > trial/rest-task.txt 2>&1
# And over an application that takes the whole screen.
open -a TextEdit LICENSE
sleep 3
osascript -e 'tell application "TextEdit" to activate' \
    -e 'tell application "System Events" to keystroke "f" using {control down, command down}' \
    > trial/full.txt 2>&1
sleep 4
screencapture -x trial/full.png
killall TextEdit 2> /dev/null
sleep 2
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
    # And with nothing else asked of the computer. macOS keeps back the timers
    # of what the user isn't in: with none of what is done about it, with each
    # part of it, then with it all, started from here and as the user does.
    looks_app="$root/trial-looks/Aloud looks.app"
    mkdir -p "$root/trial-looks"
    cp -R "$root/dist/Aloud.app" "$looks_app"
    cp target/release/aloud "$looks_app/Contents/MacOS/aloud"
    plutil -replace CFBundleIdentifier -string com.colinespinas.aloud.looks "$looks_app/Contents/Info.plist"
    codesign --force --sign - "$looks_app"
    for how in here-none here-none-thread here-told here-told-pressing here-strict \
        here-all-1 here-all-2 here-all-3 here-all-thread \
        opened-none-1 opened-none-2 opened-all-1 opened-all-2 opened-all-3; do
        said="$root/trial/again-$how.txt"
        case "$how" in
            *-all*) with="told pressing strict" ;;
            *) with="${how#*-}" ;;
        esac
        case "$how" in *thread) with="$with thread" ;; esac
        case "$how" in
            here-*) ALOUD_AWAKE="$with" ALOUD_LOG=debug target/release/aloud --live 9 > "$said" 2>&1 & ;;
            *) open -n --env ALOUD_AWAKE="$with" --env ALOUD_LOG=debug \
                --stdout "$said" --stderr "$said" "$looks_app" --args --live 9 ;;
        esac
        sleep 6
        looks="$(pgrep -f -- '--live 9' | head -1)"
        sudo -n taskinfo "$looks" > "$root/trial/again-$how-task.txt" 2>&1
        screencapture -x -t jpg "$root/trial/again-$how.jpg"
        sleep 6
        looks="$(pgrep -f -- '--live 9' | head -1)"
        [ -n "$looks" ] && kill "$looks" && echo "it had to be stopped" >> "$said"
        echo "$how: $(grep -c ' step ' "$said") steps of 8, held up:$(grep -o '[a-z]*: held up for [0-9]*' "$said" | sed 's/: held up for / /' | tr '\n' ',')"
    done
    echo "photographed: $(grep -c ' step ' trial/looks.txt) steps, held up $(grep -c 'held up' trial/looks.txt) times"
else
    tail -20 trial/looks-build.txt
fi

for picture in trial/*.bmp; do
    [ -e "$picture" ] || continue
    sips -s format png "$picture" --out "${picture%.bmp}.png" > /dev/null && rm "$picture"
done
exit "$worked"
