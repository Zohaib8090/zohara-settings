#!/bin/bash
# Test branch only. pacman -Sl and pkexec are stand-ins, so each state can be shown without a real channel.
mkdir -p /tmp/out /tmp/bin; export HOME=/tmp/h XDG_RUNTIME_DIR=/tmp/run GDK_BACKEND=x11 GSK_RENDERER=cairo LIBGL_ALWAYS_SOFTWARE=1; mkdir -p $HOME $XDG_RUNTIME_DIR; chmod 700 $XDG_RUNTIME_DIR
cat > /tmp/bin/pacman <<'P'
#!/bin/bash
if [ "$1" = -Sl ]; then cat /tmp/lists; exit 0; fi
if [ "$1" = -S ]; then echo "$*" >> /tmp/out/log-pacman.txt; echo ":: Processing package changes..."; sleep 3; echo "installing zohara-calendar..."; exit 0; fi
exec /usr/bin/pacman "$@"
P
cat > /tmp/bin/pkexec <<'P'
#!/bin/bash
echo "$*" >> /tmp/out/pkexec.log
[ -e /tmp/deny ] && exit 126
sleep 1
printf '[Desktop Entry]\nType=Application\nName=Calendar\nExec=true %%U\nIcon=x-office-calendar\nCategories=Office;Calendar;\nMimeType=text/calendar;\n' > /usr/share/applications/os.zohara.Calendar.desktop
update-desktop-database /usr/share/applications
P
chmod +x /tmp/bin/*; export PATH=/tmp/bin:$PATH
app() { printf '[Desktop Entry]\nType=Application\nName=%s\nExec=true %%U\nMimeType=%s\n' "$2" "$3" > /usr/share/applications/$1.desktop; }
app texted "Text Editor" "text/plain;"; update-desktop-database /usr/share/applications
mkdir -p $HOME/.config; printf '[Default Applications]\ntext/plain=texted.desktop\n' > $HOME/.config/mimeapps.list
lists() { case $1 in none) echo "core glibc 2-1";; stable) printf 'core glibc 2-1\nzohara-stable zohara-linkd 1-1\nzohara-stable zohara-store 1-1\n';; alpha) printf 'zohara-alpha zohara-linkd 1-1\nzohara-alpha zohara-agent 1-1\nzohara-alpha zohara-terminal 1-1\n';; ready) printf 'zohara-stable zohara-linkd 1-1\nzohara-stable zohara-calendar 0.1.0-1\n';; esac > /tmp/lists; }
Xvfb :99 -screen 0 1240x1500x24 & export DISPLAY=:99; sleep 2; openbox & sleep 1
shot() { import -window root /tmp/out/$1.png; }
size() { for i in $(seq 40); do w=$(xdotool search --onlyvisible --name "$1" | tail -1); [ -n "$w" ] && break; sleep .5; done; xdotool windowsize $w ${2:-1140} 1440; xdotool windowmove $w 20 20; xdotool windowactivate $w; sleep 5; }
stop() { kill $P; wait $P 2>/dev/null; sleep 1; }
run() { ADW_DEBUG_COLOR_SCHEME=prefer-$1 dbus-run-session -- "${@:2}" > /tmp/out/log-$N.txt 2>&1 & P=$!; }
stop() { pkill -x zohara-settings; pkill -x zohara-store; sleep 1.5; }
for s in stable ready; do lists $s; N=settings-$s; run light zohara-settings --page "Default apps"; size "Settings"; shot settings-$s; [ $s = ready ] || stop; done
click() { xdotool mousemove $1 $2; sleep .3; xdotool click 1; }
click 1083 989; sleep 2; shot flow-1-question
touch /tmp/deny; xdotool key Return; sleep 3; shot flow-2-refused; rm /tmp/deny
click 1083 989; sleep 2; xdotool key Return; sleep .6; shot flow-3-installing; sleep 5; shot flow-4-installed
cp $HOME/.config/mimeapps.list /tmp/out/log-mimeapps.txt; stop
rm /usr/share/applications/os.zohara.Calendar.desktop; update-desktop-database /usr/share/applications
for s in none stable alpha ready; do lists $s; N=store-$s; run light zohara-store; size "Store" 1100; shot store-$s; [ $s = ready ] || stop; done
click 513 1083; sleep 1.2; shot flow-5-store-installing; sleep 5; shot flow-6-store-installed; stop
lists alpha; N=store-dark; run dark zohara-store; size "Store" 1100; shot store-dark; stop
lists ready; N=settings-dark; run dark zohara-settings --page "Default apps"; size "Settings"; shot settings-dark; stop
