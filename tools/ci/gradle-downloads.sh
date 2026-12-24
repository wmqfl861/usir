#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Gets what Gradle has downloaded ready for CI's cache, and says whether there
# is anything to cache: with new=true in $GITHUB_OUTPUT, this job has
# downloaded something that was not in the cache it started from.
#
# The files that ask for the downloads would be a bad guide. Many jobs need
# only a part: they build no packages, or stop at a test that fails. A cache is
# never written again under the same name, so all later jobs would download the
# rest each time.
#
#   tools/ci/gradle-downloads.sh    from the top of the repository, after the last build
set -euo pipefail

gradle=~/.gradle
# The workflows put this file there right after the cache. What is newer did
# not come out of the cache.
restored="$gradle/init.d/maven-mirror.init.gradle"

new=0
for directory in "$gradle/caches/modules-2/files-2.1" "$gradle/wrapper/dists"; do
  # A job that failed early has neither.
  if [ ! -d "$directory" ]; then continue; fi
  # Every build writes to the wrapper's lock.
  files=$(find "$directory" -type f ! -name '*.lck' -newer "$restored" | wc -l)
  echo "$directory: $(du -sh "$directory" | cut -f1), $files new files"
  new=$((new + files))
done
if [ "$new" = 0 ]; then exit; fi

echo "new=true" >> "$GITHUB_OUTPUT"
# The daemon holds the cache open. Its lock and clean-up files are not to be
# copied (Gradle user guide, "Dependency Caching"), and the unpacked Gradle
# does not need its archive.
app/android/gradlew --stop
rm -f "$gradle"/caches/modules-2/*.lock "$gradle"/caches/modules-2/gc.properties \
  "$gradle"/wrapper/dists/*/*/*.zip
