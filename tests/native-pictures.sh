#!/bin/bash
# Starts Xfce and Cinnamon for real on a screen that nobody sees, opens Settings in them the way a person would (through the
# desktops' own commands) and takes pictures. For Zohara's own desktop only its files are there, not the desktop itself.
# usage: tests/native-pictures.sh PROGRAM FOLDER
set -u
program=$(readlink -f "$1")
mkdir -p "$2"
out=$(readlink -f "$2")
here=$(cd "$(dirname "$0")/.." && pwd)

# as the package installs it
install -Dm755 "$program" /usr/bin/zohara-settings
sh "$here/data/desktop-settings/install-files" /
install -Dm644 "$here/data/zohara-settings.desktop" /usr/share/applications/zohara-settings.desktop
install -Dm644 "$here/data/icons/scalable/apps/zohara-settings.svg" /usr/share/icons/hicolor/scalable/apps/zohara-settings.svg

shot() { import -window root "$out/$1.png" 2>/dev/null || echo "no picture of $1"; }

# $1 desktop, $2 what XDG_CURRENT_DESKTOP says, $3 display, $4 the command that starts it (may be empty)
session() {
    local name=$1 names=$2 display=$3 start=$4
    export HOME; HOME=$(mktemp -d)
    export XDG_RUNTIME_DIR=$HOME/run XDG_CONFIG_HOME=$HOME/.config DISPLAY=$display XDG_CURRENT_DESKTOP=$names DESKTOP_SESSION=$name
    export XDG_SESSION_TYPE=x11 GDK_BACKEND=x11 GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1 NO_AT_BRIDGE=1
    mkdir -m700 "$XDG_RUNTIME_DIR"
    mkdir -p "$XDG_CONFIG_HOME/zohara"
    [ "$name" != zohara ] || zohara_files
    Xvfb "$display" -screen 0 1366x900x24 +extension RANDR > /dev/null 2>&1 &
    local x=$!
    sleep 2
    export start out name here
    timeout 420 dbus-run-session -- bash -lc '
        . /etc/profile.d/zohara-desktop-settings.sh
        shot() { import -window root "$out/$name-$1.png" 2>/dev/null || echo "no picture of $1"; }
        if [ -n "$start" ]; then $start > "$out/$name-session.log" 2>&1 & sleep 25; shot 00-desktop; fi
        echo "$name: settings opens $(command -v cinnamon-settings || command -v xfce4-settings-manager)"
        case $name in
            cinnamon) cinnamon-settings > "$out/$name-app.log" 2>&1 & ;;
            xfce) xfce4-settings-manager > "$out/$name-app.log" 2>&1 & ;;
            *) zohara-settings > "$out/$name-app.log" 2>&1 & ;;
        esac
        sleep 8
        shot 01-home
        n=1
        for page in Personalization Display Sound Notifications "Power & battery" Mouse Touchpad Keyboard Accessibility Accounts "Time & language" "Privacy & security" "Network & internet" About; do
            n=$((n + 1))
            zohara-settings --page "$page"
            sleep 4
            shot "$(printf %02d $n)-$(echo "$page" | tr "A-Z &" "a-z--" | tr -s -)"
        done
        for i in 1 2 3 4; do
            zohara-settings --page Personalization; sleep 1
            xdotool mousemove 800 600; for s in $(seq 1 10); do xdotool click 5; done; sleep 1
            shot "20-personalization-$i"
        done
    ' || echo "$name: ended with $?"
    kill "$x" 2>/dev/null
    wait "$x" 2>/dev/null
}

# what the compositor and the shell keep, and what the compositor says while it runs
zohara_files() {
    export WAYLAND_DISPLAY=nothing-1
    printf '# my own notes\n[power]\nscreen_off_after = 300 # five minutes\n' > "$XDG_CONFIG_HOME/zohara/compositor.toml"
    printf 'schema = 1\n[look]\nmode = "dark"\n[[bar]]\nedge = "bottom"\nsize = 40\nvisibility = "always"\n' > "$XDG_CONFIG_HOME/zohara/desktop.toml"
    : > "$XDG_RUNTIME_DIR/zohara-settings-notice-nothing-1"
    printf 'sticky-keys off\nslow-keys off\nbounce-keys off\nmouse-keys off\nlocate-pointer off\nshake-pointer off\nmagnifier 0\ncolour-filter off\nanimations on\n' > "$XDG_RUNTIME_DIR/zohara-access-nothing-1"
    echo off > "$XDG_RUNTIME_DIR/zohara-night-light-nothing-1"
    printf '1.00\ndefault\n' > "$XDG_RUNTIME_DIR/zohara-text-size-nothing-1"
}

session xfce XFCE :91 startxfce4
session cinnamon X-Cinnamon :92 cinnamon-session-cinnamon
session zohara Zohara :93 ""
unset WAYLAND_DISPLAY
ls "$out" | wc -l
