#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Self-check of the U社 server installed in the directory above this script.
# install.sh copies it to <USIR_HOME>/bin/selfcheck, next to selfcheck.py, and
# runs it at the end of every install; run it again as root at any time:
#
#   /opt/usir/bin/selfcheck
#
# The checks themselves are in selfcheck.py and run inside the Synapse
# container (see there for what they cover). Exit status 0 when all pass.

set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
home=$(dirname "$here")

# A value stored by install.sh in .env, written as KEY='value'.
setting() {
  sed -n "s/^$1='\\(.*\\)'\$/\\1/p" "$home/.env" | tail -n 1
}

if [ ! -r "$home/.env" ]; then
  echo "没有找到 $home/.env：这个目录里没有装好的 U社 服务器。" >&2
  exit 2
fi
domain=$(setting USIR_DOMAIN)
tls=$(setting USIR_TLS)
public_ip=$(setting USIR_PUBLIC_IP)
relay_ip=$(setting USIR_RELAY_IP)
push_domain=$(setting USIR_PUSH_DOMAIN)
push_apps=""
if [ -n "$push_domain" ]; then
  # The apps in the push gateway's configuration, one per platform.
  push_apps=$(sed -n 's/^  "\([A-Za-z0-9._-]*\)":$/\1/p' "$home/config/push.yaml" | tr '\n' ' ')
fi
ca=""
if [ "$tls" = internal ]; then
  ca_file="$home/data/caddy/caddy/pki/authorities/local/root.crt"
  for _ in $(seq 1 30); do
    [ -s "$ca_file" ] && break
    sleep 1
  done
  ca=$(cat "$ca_file")
fi

compose=(docker compose --project-directory "$home" -f "$home/compose.yaml")

# check [plant]: one run of selfcheck.py. It gets what the ingress proxy last logged about
# certificates it did not get, to say why one is missing.
check() {
  local refusals
  refusals=$("${compose[@]}" logs --no-color --no-log-prefix ingress 2>/dev/null </dev/null |
    grep -F '"msg":"could not get certificate from issuer"' | tail -n 10) || true
  "${compose[@]}" exec -T -u 991:991 \
    -e USIR_CHECK_DOMAIN="$domain" \
    -e USIR_CHECK_TLS="$tls" \
    -e USIR_CHECK_CA="$ca" \
    -e USIR_CHECK_RELAY_IP="$relay_ip" \
    -e USIR_CHECK_PUBLIC_IP="$public_ip" \
    -e USIR_CHECK_PUSH_DOMAIN="$push_domain" \
    -e USIR_CHECK_PUSH_APPS="$push_apps" \
    -e USIR_CHECK_REFUSALS="$refusals" \
    -e USIR_CHECK_LOGS=stdin \
    synapse python -I -c "$(cat "$here/selfcheck.py")" "$@"
}

# First requests with made-up client addresses in every forwarding header, then
# the checks, with the logs of every container (those requests' included) on
# standard input: none of the addresses may turn up in them or in the database.
check plant </dev/null
"${compose[@]}" logs --no-color 2>&1 | check
