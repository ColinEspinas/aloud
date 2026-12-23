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
# As the settings of macOS quit it, to open it again once the screen is allowed.
osascript -l JavaScript -e 'ObjC.import("AppKit")' \
    -e "\$.NSRunningApplication.runningApplicationWithProcessIdentifier($pill).terminate" \
    > trial/quits.txt 2>&1
at=0
while kill -0 "$pill" 2> /dev/null && [ "$at" -lt 10 ]; do
    at=$((at + 1))
    sleep 0.5
done
if kill -0 "$pill" 2> /dev/null; then
    echo "FAILED it quits when macOS asks: $(cat trial/quits.txt)"
    kill "$pill"
elif grep -q 'it ends' trial/pill.txt; then
    echo "ok     it quits when macOS asks"
else
    echo "FAILED it quits when macOS asks: it ended without a word"
fi
echo "at rest:"; grep "^ *$pill " trial/rest.txt
echo "the application held up: $(grep -o '[a-z]*: held up for [0-9]*' trial/first.txt trial/pill.txt | tr '\n' ',')"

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
    # And with nothing else asked of the computer: how long the thread of the
    # windows takes to do what it is given, without what is done about it and
    # with it, started from here and as the user does.
    looks_app="$root/trial-looks/Aloud looks.app"
    mkdir -p "$root/trial-looks"
    cp -R "$root/dist/Aloud.app" "$looks_app"
    cp target/release/aloud "$looks_app/Contents/MacOS/aloud"
    plutil -replace CFBundleIdentifier -string com.colinespinas.aloud.looks "$looks_app/Contents/Info.plist"
    codesign --force --sign - "$looks_app"
    for how in opened-without-1 here-without-1 opened-1 opened-2 opened-3 opened-4 opened-5 \
        here-1 here-2 here-3 here-4 opened-without-2; do
        said="$root/trial/again-$how.txt"
        case "$how" in
            here-*) ALOUD_HELD="$how" ALOUD_LOG=debug target/release/aloud --live 9 > "$said" 2>&1 & ;;
            *) open -n --env ALOUD_HELD="$how" --env ALOUD_LOG=debug \
                --stdout "$said" --stderr "$said" "$looks_app" --args --live 9 ;;
        esac
        sleep 7
        screencapture -x -t jpg "$root/trial/again-$how.jpg"
        sleep 6
        looks="$(pgrep -f -- '--live 9' | head -1)"
        [ -n "$looks" ] && kill "$looks" && echo "it had to be stopped" >> "$said"
        echo "$how: $(grep -c ' step ' "$said") steps of 8, held up:" \
            "$(grep -o '[a-z]*: held up for [0-9]*' "$said" | sed 's/: held up for / /' | tr '\n' ',')" \
            "queue: $(grep -o 'queue: [0-9]*' "$said" | grep -o '[0-9]*' | tr '\n' ' ')"
    done
    # The pill dragged to a side, then to the bottom, by a pointer that is the
    # Mac's own, and the card that opens there.
    drag() { target/release/examples/mac drag "$@" >> "$said" 2>&1; }
    for how in drag-1 drag-2 drag-without; do
        said="$root/trial/$how.txt"
        photo() { screencapture -x -t jpg "$root/trial/$how-$1.jpg"; }
        open -n --env ALOUD_HELD="$how" --env ALOUD_LOG=debug \
            --stdout "$said" --stderr "$said" "$looks_app" --args --live 48
        sleep 4
        drag 512 55 60 400 &
        sleep 0.6
        for at in a b c d e f g h; do photo "1-held-$at"; sleep 0.08; done
        wait $!
        sleep 1.5
        photo 2-side
        bar="$(grep -o 'it landed at.*' "$said" | tail -1 | sed 's/.*: //')"
        # shellcheck disable=SC2086
        set -- $bar
        if [ $# -eq 4 ]; then
            drag $(($1 + $3 / 2)) $(($2 + $4 / 2)) 512 700 &
            sleep 0.6
            for at in a b c d e f g h; do photo "3-held-$at"; sleep 0.08; done
            wait $!
            sleep 1.5
            photo 4-bottom
            sleep 11
            photo 5-asks
        fi
        looks="$(pgrep -f -- '--live 48' | head -1)"
        [ -n "$looks" ] && kill "$looks"
        echo "$how: $(grep -o 'it landed at.*' "$said" | tr '\n' ',') held up:" \
            "$(grep -o '[a-z]*: held up for [0-9]*' "$said" | sed 's/: held up for / /' | tr '\n' ',')" \
            "queue: $(grep -o 'queue: [0-9]*' "$said" | grep -o '[0-9]*' | tr '\n' ' ')"
        sleep 1
    done
    # What it costs to only listen, drawn as often as it needs then, and always:
    # the pointer far from it, near it and still, then near it and moving.
    spent() { ps -o cputime= -p "$1" | awk -F: '{ print $(NF - 1) * 60 + $NF }'; }
    for how in rests-1 rests-always-1 rests-2 rests-always-2; do
        said="$root/trial/$how.txt"
        open -n --env ALOUD_HELD="$how" --env ALOUD_LOG=debug \
            --stdout "$said" --stderr "$said" "$looks_app" --args --live 0
        sleep 5
        looks="$(pgrep -f -- '--live 0' | head -1)"
        for where in far near moving; do
            case "$where" in
                far) target/release/examples/mac point 20 700 > /dev/null 2>&1 ;;
                near) target/release/examples/mac point 420 260 > /dev/null 2>&1 ;;
                moving) target/release/examples/mac point 420 260 620 300 18 > /dev/null 2>&1 & ;;
            esac
            sleep 4
            before="$(spent "$looks")"
            sleep 10
            after="$(spent "$looks")"
            echo "$how $where: $(echo "$before $after" | awk '{ printf "%.1f", ($2 - $1) * 10 }') % of a core," \
                "$(grep -o 'pill: [0-9]* frames a second' "$said" | tail -8 | grep -o '[0-9]*' | tr '\n' ' ')frames a second," \
                "$(grep -o 'the pointer is at.*' "$said" | tail -1)"
        done
        wait $!
        [ -n "$looks" ] && kill "$looks"
        sleep 1
    done
    # The voices as they are chosen: how it looks, then a hand that chooses.
    voices="$(mktemp -d)"
    mkdir -p trial/voices
    ALOUD_LOG=debug target/release/aloud --pictures trial/voices voices > trial/voices.txt 2>&1 &
    looks=$!
    (sleep 60; kill "$looks") > /dev/null 2>&1 &
    wait "$looks"
    echo "voices: $(ls trial/voices | wc -l) pictures"
    open -n -W --stdout "$root/trial/chosen.txt" --stderr "$root/trial/chosen.txt" \
        "$looks_app" --args --chosen "$voices" &
    waits=$!
    (sleep 300; kill "$(pgrep -f -- "--chosen $voices" | head -1)") > /dev/null 2>&1 &
    at=0
    while kill -0 "$waits" 2> /dev/null && [ "$at" -lt 300 ]; do
        at=$((at + 1))
        if grep -q "on the screen" trial/chosen.txt; then
            sleep 1
            screencapture -x trial/chosen-on-screen.png
            break
        fi
        sleep 1
    done
    wait "$waits"
    cp "$voices/chosen.png" trial/ 2> /dev/null
    echo "a hand that chooses: $(grep -o 'the voices of a graphics card.*' trial/chosen.txt), $(tail -1 trial/chosen.txt)"
    echo "photographed: $(grep -c ' step ' trial/looks.txt) steps, held up $(grep -c 'held up' trial/looks.txt) times"
else
    tail -20 trial/looks-build.txt
fi

# Two builds signed by the same one are the same application to macOS: in a
# keychain of its own, gone after.
kept="$(mktemp -d)/trial.keychain-db"
{
    security create-keychain -p trial "$kept"
    security unlock-keychain -p trial "$kept"
    security list-keychains -d user -s "$kept" "$HOME/Library/Keychains/login.keychain-db"
    ALOUD_KEYCHAIN="$kept" sh scripts/local-identity.sh
    security set-key-partition-list -S apple-tool:,apple: -s -k trial "$kept" > /dev/null
    for build in one two; do
        copy="$(dirname "$kept")/$build/Aloud.app"
        mkdir -p "$(dirname "$copy")"
        cp -R "$root/dist/Aloud.app" "$copy"
        echo "$build" > "$copy/Contents/Resources/build.txt"
        codesign --force --sign "Aloud local" "$copy" < /dev/null
        codesign --verify --strict "$copy"
        codesign -d -r- "$copy" 2> /dev/null > "trial/signed-$build.txt"
    done
    security list-keychains -d user -s "$HOME/Library/Keychains/login.keychain-db"
    security delete-keychain "$kept"
} > trial/signed.txt 2>&1
if [ -s trial/signed-one.txt ] && cmp -s trial/signed-one.txt trial/signed-two.txt \
    && ! grep -q cdhash trial/signed-one.txt; then
    echo "ok     two builds are one application: $(cat trial/signed-one.txt)"
else
    echo "FAILED two builds are one application:"
    cat trial/signed.txt trial/signed-one.txt trial/signed-two.txt
fi

for picture in trial/*.bmp; do
    [ -e "$picture" ] || continue
    sips -s format png "$picture" --out "${picture%.bmp}.png" > /dev/null && rm "$picture"
done
exit "$worked"
