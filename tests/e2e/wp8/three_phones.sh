#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Three people do things at random on two real servers, on this machine:
#
#   tests/e2e/wp8/three_phones.sh [--minutes 10] [--outages]
#   tests/e2e/wp8/three_phones.sh --seed 7 --walks 1 --worlds 1 --verbose
#
# Ada, Ben and Cleo each have the core library in a process of its own, without
# pages (app/test/three_phones/phone.dart). tests/e2e/wp8/three_phones/ has
# them write, send pictures, voice messages and files, answer, forward, take
# back, delete, pin, read, download and open pages, in private chats and in the
# channels of an open and of an encrypted community, whose members are on two
# servers. They leave the communities, are removed, banned and muted, and come
# back. Ada makes them admins, who run the communities, too, and dismisses
# them. Channels are added and removed. Meanwhile the phones lose their
# network, leave the app and are killed, and with --outages the servers cannot
# be reached at times and the lines of the phones are bad. In the end everybody
# has to show the same: nothing is missing, nothing is there twice, every file
# is the one that was sent, the unread messages are counted right, and all of
# it is still there when the app opens again.
#
# Chance picks the steps, other ones with every seed. The same seed has the same
# steps, but what comes of them also depends on how fast everything is: to see a
# failure again may take several tries. For every walk that went wrong it prints
# all steps, and what everybody showed in the end. three_phones/README.md has more
# about it, in Chinese.
#
# Needs the environment (tools/dev/env.sh up), Flutter after `flutter pub get` in
# app/, Python 3.12 and the core library for this machine (`cargo build -p usir-ffi`
# in core/, or USIR_FFI_LIBRARY). Adds the two servers to /etc/hosts if they are not
# there.

set -euo pipefail

root="$(cd "$(dirname "$0")/../../.." && pwd)"
# shellcheck source=tests/e2e/wp8/servers.sh
. "$root/tests/e2e/wp8/servers.sh"

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
dart compile exe --packages="$root/app/.dart_tool/package_config.json" \
  -o "$work/phone" "$root/app/test/three_phones/phone.dart"
python3 "$root/tests/e2e/wp8/three_phones" \
  --phone "$work/phone" --library "$USIR_FFI_LIBRARY" "$@"
