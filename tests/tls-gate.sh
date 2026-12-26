#!/bin/sh
# Tests data/zohara-tls-gate and the 1.2 version step of zohara-settings.install. Changes nothing on this computer.
cd "$(dirname "$0")/.." || exit 1
bad=0
want() { sh data/zohara-tls-gate --fixed "$2"; [ $? = "$1" ] || { echo "WRONG: $2 should be $1"; bad=1; }; }
for v in 7.3.9-zen1-1-zen 7.3.10-zen1-1-zen 7.3.11 7.4.0 7.4.0-rc6 7.4.0-rc12 7.4.1-arch1-1 7.5.0-rc1 8.0.0 6.18.68-1-lts 6.18.100 6.12.122 6.6.165 6.1.195; do want 0 "$v"; done
for v in 7.2.9-zen1-1-zen 7.2.15 7.3.8-zen1-1-zen 7.3.0-rc7 7.3 7.4.0-rc5 7.0.14 6.18.67-1-lts 6.18.56 6.19.8-zen1-1-zen 6.12.121 6.6.9 5.15.200 4.19.1 '' nonsense 7.x.9 '7.3.9;id'; do want 1 "$v"; done
t=$(mktemp)
version() { printf 'NAME="Zohara OS"\nPRETTY_NAME="Zohara OS %s"\nVERSION="%s"\nVERSION_ID="%s"\n' "$1" "$1" "$1" > "$t"; (. ./zohara-settings.install; OS_RELEASE=$t update_release); sed -n 's/^VERSION_ID="\(.*\)"/\1/p' "$t"; }
for p in 1.1:1.2 2026.10.07:1.2 1.2:1.2 1.3:1.3 2.0:2.0 1.10:1.10; do got=$(version "${p%:*}"); [ "$got" = "${p#*:}" ] || { echo "WRONG version: ${p%:*} became $got"; bad=1; }; done
rm -f "$t"
[ $bad = 0 ] && echo "all as expected"
exit $bad
