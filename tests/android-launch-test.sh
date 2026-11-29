#!/bin/bash
# Tests for data/zohara-android-launch and data/zohara-android-menu with a fake `waydroid` (no Android needed).
set -u
HERE=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
L="$HERE/data/zohara-android-launch"; M="$HERE/data/zohara-android-menu"
cat > "$T/fakewd" <<'EOS'
#!/bin/bash
# state: $T/up (exists = Android runs). Records every call in $T/calls.
echo "$*" >> "$FAKE_DIR/calls"
case "$1 $2" in
  "status "*|"status ") if [ -e "$FAKE_DIR/up" ]; then echo "Session:	RUNNING"; else echo "Session:	STOPPED"; fi ;;
  "session start") [ -e "$FAKE_DIR/never" ] || { sleep 1; : > "$FAKE_DIR/up"; } ;;
  "app list") [ -e "$FAKE_DIR/up" ] || exit 1 ;;
  *) : ;;
esac
EOS
chmod +x "$T/fakewd"
export FAKE_DIR="$T" ZOHARA_WAYDROID="$T/fakewd" ZOHARA_ANDROID_CONF="$T/android.conf" ZOHARA_ANDROID_WAIT=20 PATH="$T/nonotify:$PATH"
fails=0
ok() { if [ "$1" = 0 ]; then echo "ok   $2"; else echo "FAIL $2"; fails=$((fails+1)); fi; }
reset() { rm -f "$T/calls" "$T/up" "$T/never"; }

reset; : > "$T/up"; bash "$L" com.android.calculator2; sleep 3
grep -q '^show-full-ui' "$T/calls" && grep -q '^app launch com.android.calculator2' "$T/calls"; ok $? "running, default mode: the full window, then the app"
[ "$(grep -n '^show-full-ui' "$T/calls" | head -1 | cut -d: -f1)" -lt "$(grep -n '^app launch' "$T/calls" | head -1 | cut -d: -f1)" ]; ok $? "the window is asked for before the app"

reset; bash "$L" cc.honista.app; sleep 3
grep -q '^session start' "$T/calls" && grep -q '^app launch cc.honista.app' "$T/calls"; ok $? "stopped: Android is started, waited for, then the app is launched"

reset; : > "$T/up"; printf 'mode=windows\n' > "$T/android.conf"; bash "$L" com.android.chrome
! grep -q '^show-full-ui' "$T/calls" && grep -q '^app launch com.android.chrome' "$T/calls"; ok $? "mode windows: no full window, the app on its own"
rm -f "$T/android.conf"

reset; : > "$T/up"; printf 'mode=window\nshape=450x960\n' > "$T/android.conf"; bash "$L" com.android.chrome
grep -q '^prop set persist.waydroid.width 450$' "$T/calls" && grep -q '^prop set persist.waydroid.height 960$' "$T/calls"; ok $? "a chosen screen shape is applied to Android at launch (Android was stopped when it was chosen)"
[ "$(grep -n '^prop set persist.waydroid.width' "$T/calls" | head -1 | cut -d: -f1)" -lt "$(grep -n '^app launch' "$T/calls" | head -1 | cut -d: -f1)" ]; ok $? "and before the app opens"
reset; : > "$T/up"; printf 'shape=450x960; rm -rf /\n' > "$T/android.conf"; bash "$L" com.android.chrome
! grep -q 'width 450' "$T/calls"; ok $? "a shape that is not WIDTHxHEIGHT is ignored"
reset; : > "$T/up"; printf 'mode=windows\n' > "$T/android.conf"; bash "$L" com.android.chrome
grep -q '^prop set persist.waydroid.multi_windows true$' "$T/calls"; ok $? "window mode follows the setting too"
rm -f "$T/android.conf"

reset; : > "$T/up"; bash "$L" 'x; rm -rf /' 2>/dev/null; [ "$?" = 2 ]; ok $? "a package name with shell characters is refused"
bash "$L" 2>/dev/null; [ "$?" = 2 ]; ok $? "no package name is refused"
bash "$L" 'noDots' 2>/dev/null; [ "$?" = 2 ]; ok $? "a name without dots is refused"
[ ! -s "$T/calls" ] || ! grep -q 'app launch' "$T/calls"; ok $? "nothing was launched for the refused names"

reset; : > "$T/never"; ZOHARA_ANDROID_WAIT=3 bash "$L" com.android.calculator2 2>/dev/null; [ "$?" = 1 ]; ok $? "Android that never starts: gives up with an error"
! grep -q 'app launch' "$T/calls"; ok $? "and launches nothing"

reset; : > "$T/up"; bash "$L" --status | grep -q 'mode=window' && bash "$L" --status | grep -q 'android=running'; ok $? "--status says the mode and whether Android runs"

# the menu entries
mkdir -p "$T/apps"
printf '[Desktop Entry]\nType=Application\nName=Honista\nExec=waydroid app launch cc.honista.app\nIcon=/x.png\nActions=app-settings\n\n[Desktop Action app-settings]\nName=App Settings\nExec=waydroid app intent android.settings.APPLICATION_DETAILS_SETTINGS package:cc.honista.app\n' > "$T/apps/waydroid.cc.honista.app.desktop"
printf '[Desktop Entry]\nName=Other\nExec=waydroid app launch com.x.y; evil\n' > "$T/apps/waydroid.odd.desktop"
printf '[Desktop Entry]\nName=Mine\nExec=mine\n' > "$T/apps/mine.desktop"
export ZOHARA_APPS_DIR="$T/apps" ZOHARA_ANDROID_LAUNCH=/usr/lib/zohara/zohara-android-launch ZOHARA_MENU_SETTLE=0
bash "$M"
grep -q '^Exec=/usr/lib/zohara/zohara-android-launch cc.honista.app$' "$T/apps/waydroid.cc.honista.app.desktop"; ok $? "the app entry points at the launcher"
grep -q '^Exec=waydroid app intent' "$T/apps/waydroid.cc.honista.app.desktop" && grep -q '^Icon=/x.png' "$T/apps/waydroid.cc.honista.app.desktop"; ok $? "other lines and actions are untouched"
grep -q 'evil' "$T/apps/waydroid.odd.desktop" && grep -q '^Exec=waydroid app launch com.x.y; evil' "$T/apps/waydroid.odd.desktop"; ok $? "an odd Exec line is left alone"
grep -q '^Exec=mine$' "$T/apps/mine.desktop"; ok $? "other programs' entries are left alone"
b=$(md5sum "$T/apps/"*.desktop | md5sum); bash "$M"; [ "$b" = "$(md5sum "$T/apps/"*.desktop | md5sum)" ]; ok $? "running it twice changes nothing"
[ -z "$(ls "$T/apps" | grep -v '\.desktop$')" ]; ok $? "no temporary files are left behind"

# an entry Waydroid writes while the rewriter is already running (the path unit would not notice it)
late="$T/apps/waydroid.com.late.app.desktop"
printf '[Desktop Entry]\nName=First\nExec=waydroid app launch com.first.app\n' > "$T/apps/waydroid.com.first.app.desktop"
cat > "$T/sed-then-write" <<'EOS'
#!/bin/bash
# stands in for sed: after the first rewrite, a new entry appears, one that this round's file list does not contain
/usr/bin/sed "$@"; r=$?
[ -e "$FAKE_DIR/wrote" ] || { : > "$FAKE_DIR/wrote"; printf '[Desktop Entry]\nName=Late\nExec=waydroid app launch com.late.app\n' > "$ZOHARA_APPS_DIR/waydroid.com.late.app.desktop"; }
exit $r
EOS
mkdir -p "$T/latebin"; mv "$T/sed-then-write" "$T/latebin/sed"; chmod +x "$T/latebin/sed"
PATH="$T/latebin:$PATH" bash "$M"
grep -q '^Exec=/usr/lib/zohara/zohara-android-launch com.late.app$' "$late"; ok $? "an entry written during the run is rewritten too"
printf '[Desktop Entry]\nName=Stuck\nExec=waydroid app launch com.stuck.app\n' > "$T/apps/waydroid.com.stuck.app.desktop"
mkdir -p "$T/failbin"; printf '#!/bin/sh\nexit 1\n' > "$T/failbin/mktemp"; chmod +x "$T/failbin/mktemp"
PATH="$T/failbin:$PATH" timeout 20 bash "$M"; ok $? "an entry that cannot be rewritten does not keep it running for ever"
rm -f "$T/apps/waydroid.com.stuck.app.desktop"

# the units: a condition that stays true after the rewrite restarts the service until systemd stops watching
U="$HERE/data/zohara-android-menu"
! grep -qE '^(PathExists|PathExistsGlob|DirectoryNotEmpty)=' "$U.path"; ok $? "the path unit watches for changes only"
grep -q '^PathChanged=%h/.local/share/applications$' "$U.path"; ok $? "it watches the applications folder"
grep -q '^Wants=zohara-android-menu.service$' "$U.path"; ok $? "one pass when watching starts"
grep -q '^StartLimitIntervalSec=0$' "$U.service"; ok $? "bursts of changes never trip the start limit"
# what the package's install hook does, on an empty made-up system: it must really switch the watcher on
if command -v systemctl >/dev/null 2>&1; then
    R="$T/root"; mkdir -p "$R/usr/lib/systemd/user"; cp "$U.path" "$U.service" "$R/usr/lib/systemd/user/"
    systemctl --root="$R" --global enable zohara-android-menu.path >/dev/null 2>&1
    [ -L "$R/etc/systemd/user/default.target.wants/zohara-android-menu.path" ]; ok $? "a new install switches the watcher on at sign-in"
else
    grep -q '^WantedBy=default.target$' "$U.path"; ok $? "a new install switches the watcher on at sign-in (no systemctl here: file check only)"
fi
[ "$fails" = 0 ] && echo "all passed" || { echo "$fails failed"; exit 1; }
