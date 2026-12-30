#!/bin/bash
# Presses the switches of Apps > Extensions and Privacy & security > Extension permissions on a screen that nobody sees. For a container: it puts
# files in /usr. The program that runs extensions is a stand-in here; the real one is tested in its own repository, zohara-extensions.
# usage: tests/extensions-test.sh FOLDER-FOR-PICTURES
set -eu
mkdir -p "$1"
export PICTURES; PICTURES=$(readlink -f "$1")
export CARGO_HOME=${CARGO_HOME:-$HOME/.cargo}
export HOME; HOME=$(mktemp -d)
export XDG_CONFIG_HOME=$HOME/.config XDG_RUNTIME_DIR=$HOME/run GSK_RENDERER=cairo GDK_BACKEND=x11 NO_AT_BRIDGE=1 ADW_DEBUG_COLOR_SCHEME=prefer-dark
mkdir -p "$XDG_CONFIG_HOME"; mkdir -m700 "$XDG_RUNTIME_DIR"

Xvfb :77 -screen 0 700x620x24 > /dev/null 2>&1 &
trap 'kill %1' EXIT
export DISPLAY=:77
sleep 2
# before there is a program, and no channel here has it
dbus-run-session -- cargo test --locked live_not_offered -- --ignored

to=/usr/share/zohara/extensions/os.zohara.touch-controls
mkdir -p "$to"
cat > "$to/extension.json" <<'JSON'
{ "format": 1, "id": "os.zohara.touch-controls", "name": "Touch controls", "summary": "Buttons and a stick on the touch screen that press the keys you choose",
  "publisher": "Zohara", "version": "0.1.0", "run": "touch-controls", "needs": { "overlay": 1, "keys": 1 } }
JSON
cat > /usr/share/zohara/extensions-api.json <<'JSON'
{ "format": 1, "apis": {
  "overlay": { "permission": { "title": "Show controls on the screen", "explain": "Draws buttons over your programs and hears touches on them. It cannot see anything else on the screen" }, "versions": {} },
  "keys": { "permission": { "title": "Press keys", "explain": "Presses keys in the program you are using, while your finger is on one of its buttons. Allow this only for extensions you trust: with keys, commands can be typed too" }, "versions": {} } } }
JSON
cat > /usr/bin/zohara-extensions <<'SH'
#!/bin/sh
choices=$XDG_CONFIG_HOME/zohara/extensions.json status=$XDG_RUNTIME_DIR/zohara-extensions/status.json
mkdir -p "${status%/*}"
while grep -q '"enabled": true' "$choices"; do
    grep -q '"on": true' "$choices" && echo '{"format":1,"extensions":{"os.zohara.touch-controls":{"running":true}}}' > "$status"
    sleep 0.2
done
rm -f "$status"
SH
chmod 755 /usr/bin/zohara-extensions

dbus-run-session -- cargo test --locked live_extensions -- --ignored --nocapture
# in the log too, for whoever cannot fetch the pictures
for p in "$PICTURES"/*.png; do
    echo "PICTURE ${p##*/} $(magick "$p" -quality 60 jpg:- | base64 -w0)"
done
