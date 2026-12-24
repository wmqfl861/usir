#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Can somebody build the app from the source with nothing but docs/building.md to go by?
# Runs the commands of its section for Android, just as they stand there, on a new machine:
# a container of Ubuntu 24.04 with a user who may use sudo, and nothing else.
#
#   tests/e2e/wp9/building.sh
#
# Needs git, Python and Docker, and as much disk and time as the document says. The source
# is the last commit of this checkout, which git on that machine finds under the address
# that the document gives. Only the Java libraries come from a mirror first, as in the
# other pipelines: GitHub's machines share their addresses, and Maven Central turns away
# those that ask for much.

set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# One script with all the commands, as the later ones need what the earlier ones have set.
python3 - "$root/docs/building.md" >"$work/steps.sh" <<'PY'
import re
import sys

with open(sys.argv[1], encoding="utf-8") as document:
    android = document.read().split("\n## 安卓\n", 1)[1].split("\n## ", 1)[0]
steps = re.findall(r"^```sh\n(.*?)^```$", android, re.M | re.S)
assert steps, "the section for Android has no commands"

says = 'echo "== $(date -u +%T), $(df --output=avail -h / | tail -n 1 | tr -d " ") of disk left: {}"'
print("set -euo pipefail\ncd ~")
for number, step in enumerate(steps, 1):
    print(says.format(f"step {number} of {len(steps)}"))
    print(step)
print(says.format("built"))
print("ls -l ~/usir/app/build/app/outputs/flutter-apk/app-release.apk")
PY

git clone --quiet --bare --no-hardlinks "$root" "$work/source"
cp "$root/tools/ci/maven-mirror.init.gradle" "$work/"
cat >"$work/machine.sh" <<'SH'
set -eu
apt-get update -qq
apt-get install -y -qq sudo >/dev/null
useradd --create-home --shell /bin/bash builder
echo 'builder ALL=(ALL) NOPASSWD: ALL' >/etc/sudoers.d/builder
cat >/home/builder/.gitconfig <<'CONFIG'
[url "file:///work/source"]
	insteadOf = https://github.com/wmqfl861/usir
[safe]
	directory = *
CONFIG
mkdir -p /home/builder/.gradle/init.d
cp /work/maven-mirror.init.gradle /home/builder/.gradle/init.d/
chown -R builder: /home/builder/.gradle
exec sudo --user=builder --login bash /work/steps.sh
SH

chmod -R a+rX "$work"
docker run --rm --volume "$work:/work:ro" ubuntu:24.04 bash /work/machine.sh
