#!/bin/sh
# data/zohara-active-count against a local server: what it asks for, how often, and what happens without a network.
set -u
cd "$(dirname "$0")/.."
T=$(mktemp -d); fails=0
trap 'kill $server 2>/dev/null; rm -rf "$T"' EXIT
mkdir -p "$T/www" "$T/state" "$T/bin"
for p in first day week month; do for c in stable beta alpha; do echo x >"$T/www/$p-$c"; done; done
python3 -u -c '
import http.server, sys, functools
class H(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *a):
        pass
    def log_request(self, *a):
        open(sys.argv[2], "a").write("%s %s %s\n" % (self.path, self.headers.get("User-Agent"), self.headers.get("Cookie")))
s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(H, directory=sys.argv[1]))
open(sys.argv[3], "w").write(str(s.server_address[1])); s.serve_forever()
' "$T/www" "$T/log" "$T/port" & server=$!
while [ ! -s "$T/port" ]; do sleep 0.1; done
# a `date` that says what the test wants
printf '#!/bin/sh\nexec /usr/bin/date -d "$(cat %s/now)" "$@"\n' "$T" >"$T/bin/date"; chmod 755 "$T/bin/date"
url="http://127.0.0.1:$(cat "$T/port")"
run() { # run DATE [URL]
    echo "$1" >"$T/now"; : >"$T/log"
    PATH="$T/bin:$PATH" ZOHARA_COUNT_URL="${2:-$url}" ZOHARA_CHANNEL_FILE="$T/channel" STATE_DIRECTORY="$T/state" sh data/zohara-active-count
    echo "$?" >"$T/exit"; cut -d' ' -f1 "$T/log" | tr '\n' ' '
}
check() { if [ "$2" = "$3" ]; then echo "PASS $1"; else echo "FAIL $1: wanted '$3', got '$2'"; fails=$((fails + 1)); fi; }

echo stable >"$T/channel"
check "without a network nothing is remembered" "$(run 2026-12-02T10:00Z http://127.0.0.1:9)$(cat "$T/exit") $(ls "$T/state")" "0 "
check "the first time: day, week, month and ever" "$(run 2026-12-02T10:00Z)" "/day-stable /week-stable /month-stable /first-stable "
check "only the file name and the program name are sent" "$(cut -d' ' -f2- "$T/log" | sort -u)" "zohara-count None"
check "the same day again: nothing" "$(run 2026-12-02T23:00Z)" ""
check "the next day: the day only" "$(run 2026-12-03T00:10Z)" "/day-stable "
check "a clock set back counts nothing" "$(run 2026-11-20T12:00Z)" ""
check "a new week" "$(run 2026-12-07T09:00Z)" "/day-stable /week-stable "
check "a new month in the same week" "$(run 2027-01-01T09:00Z; run 2027-01-02T09:00Z)" "/day-stable /week-stable /month-stable /day-stable "
echo alpha >"$T/channel"
check "the channel the computer follows" "$(run 2027-01-04T09:00Z)" "/day-alpha /week-alpha "
echo 'x; rm -rf /' >"$T/channel"
check "an odd channel counts as stable" "$(run 2027-01-05T09:00Z)" "/day-stable "
rm "$T/www/day-stable"
check "a failed download is tried again" "$(run 2027-01-06T09:00Z; echo x >"$T/www/day-stable"; run 2027-01-06T11:00Z)" "/day-stable /day-stable "
echo "failures: $fails"; exit $((fails > 0))
