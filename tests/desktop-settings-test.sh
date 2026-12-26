#!/bin/sh
# The stand-ins for Cinnamon's and Xfce's settings programs: which program opens, on which desktop, and the way back.
# Runs on a copy with other paths; nothing of this computer is changed.
set -eu
cd "$(dirname "$0")/.."
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
sh data/desktop-settings/install-files "$T"
fail() { echo "FAILED: $1"; exit 1; }
is() { [ "$2" = "$3" ] || fail "$1: '$2' instead of '$3'"; echo "ok: $1"; }

# the copy uses its own /usr/bin, with stand-ins that say who was started
mkdir -p "$T/usr/bin" "$T/home"
for f in "$T/etc/profile.d/zohara-desktop-settings.sh" "$T/usr/lib/zohara/settings-command"; do
    sed -i -e "s#/usr/bin/#$T/usr/bin/#g" -e "s#/usr/lib/zohara#$T/usr/lib/zohara#g" -e "s#/usr/share/zohara#$T/usr/share/zohara#g" "$f"
done
cat > "$T/usr/bin/zohara-settings" <<'S'
#!/bin/sh
if [ "$1" = --settings-app ]; then
    case "$2 ${3:-}" in "cinnamon-settings display") echo Display ;; "xfce4-mouse-settings ") echo Mouse ;; esac
else
    echo "ours $*"
fi
S
for p in cinnamon-settings xfce4-mouse-settings; do printf '#!/bin/sh\necho "theirs %s $*"\n' "$p" > "$T/usr/bin/$p"; done
chmod 755 "$T/usr/bin/"*

# signs in to desktop $1 and runs $2 as a program started there would
session() {
    env -i HOME="$T/home" XDG_CURRENT_DESKTOP="$1" DESKTOP_SESSION="${3:-}" PATH="$T/usr/bin:/usr/bin:/bin" sh -c ". '$T/etc/profile.d/zohara-desktop-settings.sh'; $2"
}
is "Cinnamon opens ours" "$(session X-Cinnamon 'cinnamon-settings display')" "ours --page Display"
is "Cinnamon, known by the sign-in entry only" "$(session '' 'cinnamon-settings display' cinnamon)" "ours --page Display"
is "a part we do not have opens theirs" "$(session X-Cinnamon 'cinnamon-settings panel 1')" "theirs cinnamon-settings panel 1"
is "Xfce opens ours" "$(session XFCE xfce4-mouse-settings)" "ours --page Mouse"
is "Plasma is left alone" "$(session KDE 'cinnamon-settings display; echo $PATH')" "$(printf 'theirs cinnamon-settings display\n%s' "$T/usr/bin:/usr/bin:/bin")"
is "a path left over in Plasma still opens theirs" "$(session KDE "$T/usr/lib/zohara/settings-bin/cinnamon-settings display")" "theirs cinnamon-settings display"
is "the menus of Cinnamon come first" "$(session X-Cinnamon 'echo $XDG_DATA_DIRS')" "$T/usr/share/zohara/desktop-settings/cinnamon:/usr/local/share:/usr/share"
is "a second sign-in shell adds nothing" "$(session X-Cinnamon ". '$T/etc/profile.d/zohara-desktop-settings.sh'; echo \$XDG_DATA_DIRS")" "$T/usr/share/zohara/desktop-settings/cinnamon:/usr/local/share:/usr/share"

# the switch in Settings
mkdir -p "$T/home/.config/zohara"
inside=$(session X-Cinnamon "touch \$HOME/.config/zohara/keep-desktop-settings; cinnamon-settings display")
is "their own programs are back at once" "$inside" "theirs cinnamon-settings display"
is "and the menus at the next sign-in" "$(session X-Cinnamon 'echo ${XDG_DATA_DIRS:-none}')" "none"
rm "$T/home/.config/zohara/keep-desktop-settings"
is "and ours again without the file" "$(session X-Cinnamon 'cinnamon-settings display')" "ours --page Display"

# without Zohara Settings (being taken off, broken) theirs opens
mv "$T/usr/bin/zohara-settings" "$T/usr/bin/gone"
is "theirs opens when ours cannot" "$(session X-Cinnamon 'cinnamon-settings display')" "theirs cinnamon-settings display"

# the menu entries
M=$T/usr/share/zohara/desktop-settings
grep -q '^Exec=zohara-settings$' "$M/cinnamon/applications/cinnamon-settings.desktop" || fail "Cinnamon's main entry is ours"
grep -q '^NoDisplay=true$' "$M/xfce/applications/xfce4-mouse-settings.desktop" || fail "the parts do not show"
for f in "$M"/*/applications/*.desktop; do
    grep -q '^OnlyShowIn=\|^NotShowIn=' "$f" || fail "$f would change other desktops"
done
if command -v desktop-file-validate > /dev/null; then
    desktop-file-validate "$M"/*/applications/*.desktop || fail "a menu entry is not valid"
fi
echo "ok: menu entries"

# the entries of the packages that are installed here (the build machine has them; elsewhere there are none)
missing=
for f in /usr/share/applications/cinnamon-settings*.desktop /usr/share/applications/cinnamon-*-panel.desktop; do
    [ ! -e "$f" ] || [ -e "$M/cinnamon/applications/${f##*/}" ] || missing="$missing ${f##*/}"
done
for f in $(grep -l 'X-XFCE-SettingsDialog\|Exec=xfce4-settings' /usr/share/applications/*.desktop 2>/dev/null); do
    # the preferences of the file manager and of the terminal belong to those programs and stay
    case ${f##*/} in thunar-*|xfce4-terminal-*) continue ;; esac
    [ -e "$M/xfce/applications/${f##*/}" ] || missing="$missing ${f##*/}"
done
[ -z "$missing" ] || fail "settings entries that would still show:$missing"
echo "all fine"
