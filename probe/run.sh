#!/usr/bin/env bash
# Does a simulated push start the notification extension?
set -uo pipefail
cd "$(dirname "$0")"
xcodebuild -version
udid=$(../tools/ci/ios_simulator.py) || exit 1
gems=$(dirname "$(gem which xcodeproj 2>/dev/null || true)")
ruby make_project.rb || { sudo gem install xcodeproj --no-document && ruby make_project.rb; }
xcodebuild -project Probe.xcodeproj -target Probe -configuration Debug -sdk iphonesimulator \
  -arch arm64 SYMROOT="$PWD/build" build > build.log 2>&1 || { tail -40 build.log; exit 1; }
tail -2 build.log
app=build/Debug-iphonesimulator/Probe.app
ls "$app" "$app/PlugIns"
codesign -d --entitlements - "$app/PlugIns/Service.appex" 2>&1 | tail -8
xcrun simctl install "$udid" "$app"
xcrun simctl launch "$udid" org.usir.probe
sleep 6
echo "== push with the app in front"
xcrun simctl push "$udid" org.usir.probe push.apns
sleep 12
echo "== push after the app was ended"
xcrun simctl terminate "$udid" org.usir.probe
sleep 2
xcrun simctl push "$udid" org.usir.probe push.apns
sleep 12
xcrun simctl launch "$udid" org.usir.probe
sleep 5
xcrun simctl spawn "$udid" log show --last 3m --style compact \
  --predicate 'eventMessage CONTAINS "PROBE"' | cut -c1-260 | tail -60
echo "== what the system says about the extension"
xcrun simctl spawn "$udid" log show --last 3m --style compact \
  --predicate 'eventMessage CONTAINS[c] "org.usir.probe.Service" OR eventMessage CONTAINS[c] "mutable" OR eventMessage CONTAINS[c] "service extension"' \
  | cut -c1-300 | tail -40
