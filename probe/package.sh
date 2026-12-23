#!/usr/bin/env bash
# What is in the package.
set -uo pipefail
app="$1"
find "$app" -maxdepth 3 \( -name '*.framework' -o -name '*.appex' -o -name '*.dylib' \) | sort
for file in "$app/Runner" "$app"/Frameworks/*.framework "$app"/PlugIns/*.appex; do
  if [ -d "$file" ]; then name=$(basename "$file"); file="$file/${name%.*}"; fi
  [ -f "$file" ] || { echo "no $file"; continue; }
  echo "== $file: $(lipo -archs "$file"), $(stat -f %z "$file") bytes"
done
extension="$app/PlugIns/NotificationService.appex"
otool -L "$extension/NotificationService" | head -20
otool -l "$extension/NotificationService" | grep -A2 LC_RPATH
plutil -p "$extension/Info.plist" | head -40
codesign -d --entitlements - "$extension" 2>&1 | tail -12
core="$app/Frameworks/UsirCore.framework/UsirCore"
nm -gU "$core" | grep -c . ; nm -gU "$core" | grep 'usir_notice'
size -m "$core" | grep -E 'Segment|total' | head -20
