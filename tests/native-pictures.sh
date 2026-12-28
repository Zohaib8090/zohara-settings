#!/bin/bash
# Starts Xfce and Cinnamon for real on a screen that nobody sees, opens Settings in them the way a person would (through the
# desktops' own commands) and takes pictures. For Zohara's own desktop only its files are there, not the desktop itself.
# usage: tests/native-pictures.sh PROGRAM FOLDER xfce|cinnamon|zohara
set -u
program=$(readlink -f "$1")
out=$(mktemp -d)
here=$(cd "$(dirname "$0")/.." && pwd)

# a normal user and a system bus, as on a real computer: Cinnamon does not start without them
useradd -m tester 2>/dev/null
mkdir -p /run/dbus
dbus-uuidgen --ensure
[ -S /run/dbus/system_bus_socket ] || dbus-daemon --system --fork

# as the package installs it
install -Dm755 "$program" /usr/bin/zohara-settings
sh "$here/data/desktop-settings/install-files" /
install -Dm644 "$here/data/zohara-settings.desktop" /usr/share/applications/zohara-settings.desktop
install -Dm644 "$here/data/icons/scalable/apps/zohara-settings.svg" /usr/share/icons/hicolor/scalable/apps/zohara-settings.svg

# $1 desktop, $2 what XDG_CURRENT_DESKTOP says, $3 display, $4 the command that starts it (may be empty)
session() {
    local name=$1 names=$2 display=$3 start=$4
    export HOME; HOME=$(mktemp -d)
    export XDG_RUNTIME_DIR=$HOME/run XDG_CONFIG_HOME=$HOME/.config DISPLAY=$display XDG_CURRENT_DESKTOP=$names DESKTOP_SESSION=$name
    export XDG_SESSION_TYPE=x11 GDK_BACKEND=x11 GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1 NO_AT_BRIDGE=1
    mkdir -m700 "$XDG_RUNTIME_DIR"
    mkdir -p "$XDG_CONFIG_HOME/zohara"
    [ "$name" != zohara ] || zohara_files
    chmod 777 "$out"
    chown -R tester: "$HOME"
    Xvfb "$display" -screen 0 1280x1700x24 +extension RANDR > /dev/null 2>&1 &
    local x=$!
    sleep 2
    export start out name here
    timeout 420 runuser -u tester -- dbus-run-session -- bash -lc '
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
        # a tall window: most pages fit whole
        for w in $(xdotool search --onlyvisible --class zohara); do xdotool windowmove "$w" 0 0 windowsize "$w" 1240 1600; done
        sleep 1
        shot 01-home
        n=1
        for page in Personalization Display Sound Notifications "Power & battery" Mouse Touchpad Keyboard Accessibility Accounts "Time & language" "Privacy & security" "Network & internet" About; do
            n=$((n + 1))
            zohara-settings --page "$page"
            sleep 4
            shot "$(printf %02d $n)-$(echo "$page" | tr "A-Z &" "a-z--" | tr -s -)"
        done
        # the end of the longest page, and the shortcuts window
        first=$(cat "$XDG_CONFIG_HOME"/zohara/*.toml 2>/dev/null | sha256sum)
        zohara-settings --page Personalization; sleep 2
        xdotool mousemove 800 700; for s in $(seq 1 60); do xdotool click 5; done; sleep 1
        shot 20-personalization-end
        # scrolling a page changes nothing on it, whatever the pointer passes over
        before=$first
        for x in 900 1150; do
            zohara-settings --page Home; sleep 1; zohara-settings --page Personalization; sleep 2
            xdotool mousemove $x 1000; for s in $(seq 1 40); do xdotool click 5; sleep 0.05; done; sleep 2
        done
        [ "$before" = "$(cat "$XDG_CONFIG_HOME"/zohara/*.toml 2>/dev/null | sha256sum)" ] && echo "$name: scrolling changed nothing" || echo "$name: FAIL scrolling changed a setting"
        zohara-settings --page Keyboard; sleep 2
        xdotool mousemove 740 235 click 1; sleep 3
        shot 21-shortcuts
    ' || echo "$name: ended with $?"
    kill "$x" 2>/dev/null
    wait "$x" 2>/dev/null
}

# what the compositor and the shell keep, and what the compositor says while it runs
zohara_files() {
    export WAYLAND_DISPLAY=nothing-1
    printf '# my own notes\n[power]\nscreen_off_after = 300 # five minutes\n' > "$XDG_CONFIG_HOME/zohara/compositor.toml"
    # where the desktop's package is installed Settings starts from its own file, as for a new person
    [ -f /usr/share/zohara/desktop.toml ] || printf 'schema = 1\n[look]\nmode = "dark"\n[[bar]]\nedge = "bottom"\nsize = 40\nvisibility = "always"\n' > "$XDG_CONFIG_HOME/zohara/desktop.toml"
    : > "$XDG_RUNTIME_DIR/zohara-settings-notice-nothing-1"
    printf 'sticky-keys off\nslow-keys off\nbounce-keys off\nmouse-keys off\nlocate-pointer off\nshake-pointer off\nmagnifier 0\ncolour-filter off\nanimations on\n' > "$XDG_RUNTIME_DIR/zohara-access-nothing-1"
    echo off > "$XDG_RUNTIME_DIR/zohara-night-light-nothing-1"
    printf '1.00\ndefault\n' > "$XDG_RUNTIME_DIR/zohara-text-size-nothing-1"
}

case $3 in
    xfce) session xfce XFCE :91 startxfce4 ;;
    cinnamon) session cinnamon X-Cinnamon :92 cinnamon-session-cinnamon ;;
    zohara) session zohara Zohara :93 "" ;;
esac
mkdir -p "$2"
cp "$out"/* "$2"
ls "$2" | grep -c png
