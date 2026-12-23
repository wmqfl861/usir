#!/usr/bin/env bash
# The real app starts its real extension.
set -uo pipefail
cd "$(dirname "$0")/.."
udid="$1"
app="$2"
probe/package.sh "$app"
xcrun simctl install "$udid" "$app"
xcrun simctl launch "$udid" org.usir.app --probe
sleep 40
show() { xcrun simctl spawn "$udid" log show --last 3m --style compact --predicate "$1" | cut -c1-420; }
echo "== the app and its extension"
show 'eventMessage CONTAINS "PROBE" AND process != "log"' | sort -u | head -200
echo "== the extension's own log"
show 'subsystem == "org.usir.app"' | tail -20
echo "== the extension's process"
show 'process == "NotificationService"' | tail -40
find ~/Library/Logs/DiagnosticReports -name 'NotificationService*' -mmin -10 2>/dev/null | head -1 | while read -r crash; do head -c 6000 "$crash"; done
xcrun simctl terminate "$udid" org.usir.app
