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
to=/usr/share/zohara/extensions/os.zohara.key-sounds
mkdir -p "$to"
# as its package has it
cat > "$to/extension.json" <<'JSON'
{
  "format": 1,
  "id": "os.zohara.key-sounds",
  "name": "Key sounds",
  "summary": "Every key press sounds like a mechanical keyboard, a typewriter or something else",
  "publisher": "Zohara",
  "version": "0.4.0",
  "run": "key-sounds",
  "needs": { "key-sounds": 1 },
  "options": [
    {
      "id": "sound",
      "title": "Sound",
      "explain": "Press any key to hear it",
      "usual": "clicky",
      "choices": [
        { "id": "clicky", "title": "Clicky switch" },
        { "id": "deep", "title": "Deep switch" },
        { "id": "soft", "title": "Soft switch" },
        { "id": "spring", "title": "Old computer keyboard" },
        { "id": "typewriter", "title": "Typewriter" },
        { "id": "wood", "title": "Wooden blocks" },
        { "id": "drops", "title": "Water drops" }
      ]
    },
    { "id": "volume", "title": "Volume", "usual": 60, "from": 0, "to": 100, "unit": "%" },
    { "id": "up", "title": "When a key comes up", "explain": "A second, quieter sound, as a real keyboard has", "usual": true },
    {
      "id": "own",
      "title": "Space and Enter sound different",
      "explain": "Off, every key sounds alike. The typewriter rings its bell on Enter only while this is on",
      "usual": true
    },
    {
      "id": "from",
      "title": "Keyboards",
      "usual": "both",
      "choices": [
        { "id": "both", "title": "All keyboards" },
        { "id": "screen", "title": "Only the on-screen one" },
        { "id": "real", "title": "Only real ones" }
      ]
    }
  ]
}
JSON
keyboard_theme() { # NAME TITLE BOARD KEY LETTER ENTER CORNERS
    local folder=/usr/share/zohara/extensions/os.zohara.keyboard-$1 colours
    mkdir -p "$folder"
    echo '{ "format": 1, "id": "os.zohara.keyboard-'"$1"'", "name": "'"$2"'", "summary": "A look for the keyboard", "publisher": "Zohara", "version": "1.0", "keyboard-theme": "theme.json" }' > "$folder/extension.json"
    colours='{ "board": "'"$3"'", "key": "'"$4"'", "letter": "'"$5"'", "special": "'"$4"'", "enter": "'"$6"'" }'
    echo '{ "format": 1, "keys": { "corners": '"$7"' }, "dark": '"$colours"', "light": '"$colours"' }' > "$folder/theme.json"
}
keyboard_theme blueprint Blueprint '#17406b' '#1b4877' '#eef5fb' '#f2c14e' 2
keyboard_theme desk-keys 'Desk keys' '#25231f' '#4a463e' '#f3eee2' '#b4531f' '[5,5,5,5]'
cat > /usr/share/zohara/extensions-api.json <<'JSON'
{ "format": 1, "apis": {
  "overlay": { "permission": { "title": "Show controls on the screen", "explain": "Draws buttons over your programs and hears touches on them. It cannot see anything else on the screen" }, "versions": {} },
  "keys": { "permission": { "title": "Press keys", "explain": "Presses keys in the program you are using, while your finger is on one of its buttons. Allow this only for extensions you trust: with keys, commands can be typed too" }, "versions": {} },
  "key-sounds": { "permission": {"title": "Play a sound for each key", "explain": "The system plays sounds of this extension when you press a key. The extension is told nothing: not which key, and not that one was pressed. It is silent in password boxes that the desktop can recognise, and on the lock screen"}, "versions": {} } } }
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
