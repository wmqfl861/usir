#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# For CI on GitHub's hosted runners only: gives Docker, and a server that
# server/deploy/install.sh sets up there, a network with nothing in it yet.
#
# The script wants TCP 443 and a dozen other ports to itself, and its containers
# use the machine's network. On part of the runners a program of the platform,
# outbound-proxy, holds TCP 443 from the start (#120). It is not ours to stop:
# the runner's own connections may go through it. So Docker moves into the
# network namespace "usir", which has every port free and reaches the internet
# through the runner, as a container does. What is to run beside the server's
# containers, "on the same machine", joins it there:
#
#   tools/ci/own-network.sh
#   sudo nsenter --net=/run/netns/usir <command>
#
# `docker` itself works from everywhere, its socket is a file. Run this before
# the job starts any container: it restarts Docker.

set -euo pipefail

NAME=usir
# The two ends of the cable between the runner and the namespace.
OUTSIDE=10.213.80.1
INSIDE=10.213.80.2

if [ "${GITHUB_ACTIONS:-}" != "true" ]; then
  echo "error: only for GitHub Actions runners: it moves Docker into another network" >&2
  exit 2
fi

sudo ip netns add "$NAME"
sudo ip link add usir0 type veth peer name eth0 netns "$NAME"
sudo ip address add "$OUTSIDE/30" dev usir0
sudo ip link set usir0 up
sudo ip -n "$NAME" address add "$INSIDE/30" dev eth0
sudo ip -n "$NAME" link set lo up
sudo ip -n "$NAME" link set eth0 up
sudo ip -n "$NAME" route add default via "$OUTSIDE"

# Out through the runner. The rules go behind those of the platform and of
# Docker, which leaves the policy of FORWARD at DROP.
sudo sysctl -qw net.ipv4.ip_forward=1
sudo iptables -t nat -A POSTROUTING -s "$INSIDE" ! -o usir0 -j MASQUERADE
sudo iptables -A FORWARD -i usir0 -j ACCEPT
sudo iptables -A FORWARD -o usir0 -m conntrack --ctstate RELATED,ESTABLISHED -j ACCEPT

# The runner's resolver listens on its loopback address only, which is another
# one in the namespace. It answers on the cable too now, and everybody asks there.
sudo mkdir -p /etc/systemd/resolved.conf.d
printf '[Resolve]\nDNSStubListenerExtra=%s\n' "$OUTSIDE" |
  sudo tee /etc/systemd/resolved.conf.d/usir.conf >/dev/null
sudo systemctl restart systemd-resolved
printf 'nameserver %s\noptions edns0 trust-ad\n' "$OUTSIDE" | sudo tee /etc/resolv.conf.usir >/dev/null
sudo mv /etc/resolv.conf.usir /etc/resolv.conf

# containerd starts the containers, so those with host networking are where it
# is. Not with systemd's NetworkNamespacePath=: that gives each unit its own view
# of the mounts too, and containerd finds nothing where Docker mounted an image.
for unit in containerd docker; do
  start=$(systemctl cat "$unit.service" | sed -n 's/^ExecStart=\(.\)/\1/p' | tail -n 1)
  sudo mkdir -p "/etc/systemd/system/$unit.service.d"
  # The limit is on starts in a minute. On some runners the platform has started
  # Docker twice by now, and ci-docker-mirror.sh will do it once more.
  sudo tee "/etc/systemd/system/$unit.service.d/usir.conf" >/dev/null <<EOF
[Unit]
StartLimitIntervalSec=0
[Service]
ExecStart=
ExecStart=/usr/bin/nsenter --net=/run/netns/$NAME $start
EOF
done
sudo systemctl daemon-reload
sudo systemctl restart containerd docker

# Nothing listens there, and names are resolved there.
listening=$(sudo nsenter --net="/run/netns/$NAME" ss -Hlntu)
if [ -n "$listening" ]; then
  echo "error: something listens in the new network already:" >&2
  echo "$listening" >&2
  exit 1
fi
sudo nsenter --net="/run/netns/$NAME" getent ahostsv4 github.com >/dev/null || {
  echo "error: no name can be resolved in the new network" >&2
  exit 1
}
echo "Docker is in the network namespace $NAME now, where every port is free"
