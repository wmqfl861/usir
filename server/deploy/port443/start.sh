#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
#
# Starts HAProxy, which shares port 443 between the ingress proxy and the relay
# (haproxy.cfg), with what that configuration has to know about this machine. Runs in
# the container; the shell is the one of its image, BusyBox.

set -eu

# Not every machine has IPv6.
[ ! -e /proc/net/if_inet6 ] || export USIR_IPV6=1

# How many connections there can be at once: one for every 256 KB of memory. An idle one
# takes about 50 KB, most of it in the ingress proxy, so that all of them together take a
# fifth of the memory. HAProxy needs two files for each. The container's own limit of
# files counts where it is lower.
read -r _ memory _ </proc/meminfo # MemTotal, in KB
# shellcheck disable=SC3045 # BusyBox has it
files=$(ulimit -Hn)
if [ "$files" = unlimited ] || [ "$files" -gt $((memory / 128)) ]; then
  files=$((memory / 128))
fi
export USIR_FILES="$files"
export USIR_CONNECTIONS=$((files / 2))
export USIR_CONNECTIONS_OF_ONE=$((files / 8))

# Caddy takes the port while the CA looks for its answer to a challenge, when nobody
# else has it: as a rule only on the first start.
if nc -z 127.0.0.1 443; then
  echo "Port 443 is in use. Waiting until it is free."
  while nc -z 127.0.0.1 443; do sleep 0.2; done
fi

exec haproxy -db -f /usr/local/etc/haproxy/haproxy.cfg
