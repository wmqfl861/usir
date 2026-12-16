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
ca=""
if [ "$tls" = internal ]; then
  ca_file="$home/data/caddy/caddy/pki/authorities/local/root.crt"
  for _ in $(seq 1 30); do
    [ -s "$ca_file" ] && break
    sleep 1
  done
  ca=$(cat "$ca_file")
fi

exec docker compose --project-directory "$home" -f "$home/compose.yaml" \
  exec -T -u 991:991 \
  -e USIR_CHECK_DOMAIN="$domain" \
  -e USIR_CHECK_TLS="$tls" \
  -e USIR_CHECK_CA="$ca" \
  -e USIR_CHECK_RELAY_IP="$relay_ip" \
  -e USIR_CHECK_PUBLIC_IP="$public_ip" \
  synapse python -I - <"$here/selfcheck.py"
