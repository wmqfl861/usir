#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# The app on an iPhone simulator, with the core library of its package and real servers:
#
#   tests/e2e/wp9/ios_server.sh <simulator> <log file>
#
# Runs what tests/e2e/wp7/android_app.sh and tests/e2e/wp8/android_app.sh run on Android:
# app/integration_test/server_test.dart signs up on hs1 of the development environment with an
# email address, a key identity and a Google account, and goes through the three tabs; in
# two_people_test.dart people from hs1 and hs2 meet in communities and come to a private chat.
# In away_test.dart somebody writes while the user is in another app and the system has stopped
# this one, and once more when the phone has gone to another network.
# A Mac on GitHub runs no containers, so servers.py starts the servers as programs of the Mac,
# whose network the simulator shares.
#
# Needs macOS, Flutter, Rust, sudo, a simulator that has started, and what servers.py says.

set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <simulator> <log file>" >&2
  exit 2
fi
root="$(cd "$(dirname "$0")/../../.." && pwd)"

if [ -z "${USIR_SERVERS:-}" ]; then
  for name in hs1.usir.test hs2.usir.test; do
    grep -q " $name\$" /etc/hosts || echo "127.0.0.1 $name" | sudo tee -a /etc/hosts >/dev/null
  done
  (cd "$root/server/directory" && cargo build --locked)
  export USIR_DIRECTORY="$root/server/directory/target/debug/usir-directory"
  USIR_SERVERS="$(mktemp -d)/servers"
  export USIR_SERVERS
  status=0
  python3 "$root/tests/e2e/wp9/servers.py" "$USIR_SERVERS" -- "$0" "$@" || status=$?
  if [ "$status" != 0 ]; then tail -n 60 "$USIR_SERVERS"/*.log >&2; fi
  exit "$status"
fi

simulator="$1"
log="$2"
# shellcheck source=tests/e2e/wp9/simulator.sh
. "$root/tests/e2e/wp9/simulator.sh"
xcrun simctl keychain "$simulator" add-root-cert "$USIR_SERVERS/ca.crt"
cd "$root/app"

# Each of the three runs, also when one before it has failed.
status=0
../tools/ci/device-test.sh "$simulator" integration_test/server_test.dart "$log" || status=1
../tools/ci/device-test.sh "$simulator" integration_test/two_people_test.dart "$log.two-people" ||
  status=1

# In another network the phone has another address. So hs1 is at one of the Mac's, which goes
# away when the phone changes its network, and then at the other one.
addresses=(10.9.8.7 10.9.8.8)
at=0

# Says where hs1 is.
hs1_at() {
  sudo sed -i '' "s/^.* hs1\.usir\.test\$/$1 hs1.usir.test/" /etc/hosts
  sudo dscacheutil -flushcache
  sudo killall -HUP mDNSResponder
}

# go_to <0 or 1>: hs1 is at this address, and only there.
go_to() {
  sudo ifconfig lo0 alias "${addresses[$1]}" netmask 255.255.255.255
  hs1_at "${addresses[$1]}"
  sudo ifconfig lo0 -alias "${addresses[$((1 - $1))]}" 2>/dev/null || true
  at="$1"
}

cleanup() {
  stop_test
  hs1_at 127.0.0.1
  for address in "${addresses[@]}"; do sudo ifconfig lo0 -alias "$address" 2>/dev/null || true; done
}
trap cleanup EXIT

prepare() { go_to 0; }
allow() { :; }
do_step() {
  case "$1" in
    # When the system ends the app, the test ends with it.
    stay-away) stay_away || true ;;
    change-network) go_to $((1 - at)) ;;
    *) fail 'the test wants what this script does not know' ;;
  esac
}
run_with_steps integration_test/away_test.dart "$log.away" || status=1
grep -o 'USIR_AWAY .*' "$log.away" || true
[ "$status" = 0 ]
