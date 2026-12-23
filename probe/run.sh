#!/usr/bin/env bash
# Can the app start its own notification extension, the way the system does?
set -uo pipefail
cd "$(dirname "$0")"
udid="$1"
ruby make_project.rb || { sudo gem install xcodeproj --no-document && ruby make_project.rb; }
xcodebuild -project Probe.xcodeproj -target Probe -configuration Debug -sdk iphonesimulator \
  -arch arm64 SYMROOT="$PWD/build" build > build.log 2>&1 || { grep -n "error" build.log | head -20; tail -40 build.log; exit 1; }
tail -2 build.log
app=build/Debug-iphonesimulator/Probe.app
xcrun simctl install "$udid" "$app"
xcrun simctl launch "$udid" org.usir.probe
sleep 15
xcrun simctl spawn "$udid" log show --last 2m --style compact \
  --predicate 'eventMessage CONTAINS "PROBE" AND process != "log"' | cut -c1-420 | sort -u | head -300
echo "== the extension's process"
xcrun simctl spawn "$udid" log show --last 2m --style compact \
  --predicate 'process == "Service"' | cut -c1-300 | tail -30
echo "== what the system says about it"
xcrun simctl spawn "$udid" log show --last 2m --style compact \
  --predicate '(process == "pkd" OR process == "runningboardd" OR process == "Probe" OR process == "SpringBoard") AND eventMessage CONTAINS[c] "org.usir.probe.Service"' \
  | cut -c1-300 | tail -30
xcrun simctl uninstall "$udid" org.usir.probe
