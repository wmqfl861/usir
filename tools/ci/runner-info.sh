#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Prints the processor, cores, memory and free disk of the CI runner, also into
# the job summary, so build times can be compared across runners (docs/adr):
# GitHub's machines of one kind do not all have the same processor.
set -euo pipefail

case "$(uname -s)" in
  Darwin)
    processor=$(sysctl -n machdep.cpu.brand_string)
    cores=$(sysctl -n hw.ncpu)
    memory="$(( $(sysctl -n hw.memsize) / 1024 / 1024 / 1024 )) GiB"
    os="macOS $(sw_vers -productVersion) $(uname -m)"
    ;;
  *)
    processor=$(awk -F': ' '/^model name/ {print $2; exit}' /proc/cpuinfo)
    cores=$(nproc)
    memory=$(free -g | awk '/^Mem:/ {print $2 " GiB"}')
    os="$(sed -n 's/^PRETTY_NAME="\(.*\)"$/\1/p' /etc/os-release) $(uname -m)"
    ;;
esac
disk=$(df -h . | awk 'NR == 2 {print $4 " free of " $2}')

info="runner: $os, $cores cores (${processor:-unknown processor}), $memory memory, disk $disk"
echo "$info"
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
  echo "- $info" >> "$GITHUB_STEP_SUMMARY"
fi
