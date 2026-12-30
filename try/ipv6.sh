#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Three phones at random, some of them in a network that has only IPv6 and a translator to
# IPv4, as several phone companies have and as Apple tries every app in.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
. tests/e2e/wp8/servers.sh
echo "10.231.0.11 turn3478.usir.test
10.231.0.21 turn3479.usir.test" | sudo tee -a /etc/hosts > /dev/null

net=usir-v6
state="$(mktemp -d)"
sudo ip netns add $net
sudo ip link add v6out type veth peer name v6in netns $net
sudo ip addr add fd00:6464:1::1/64 dev v6out nodad
sudo ip link set v6out up
sudo ip -n $net addr add fd00:6464:1::2/64 dev v6in nodad
sudo ip -n $net link set v6in up
sudo ip -n $net link set lo up
sudo ip -n $net -6 route add default via fd00:6464:1::1
cat > "$state/tayga.conf" <<END
tun-device nat64
ipv4-addr 10.232.0.1
prefix fd00:6464:64::/96
dynamic-pool 10.232.0.0/24
data-dir $state
END
sudo tayga --mktun -c "$state/tayga.conf"
sudo ip link set nat64 up
sudo ip route add 10.232.0.0/24 dev nat64
sudo ip -6 route add fd00:6464:64::/96 dev nat64
sudo sysctl -qw net.ipv6.conf.all.forwarding=1 net.ipv4.ip_forward=1
sudo iptables -I DOCKER-USER -i nat64 -j ACCEPT
sudo iptables -I DOCKER-USER -o nat64 -j ACCEPT
# Docker drops what comes for a container from another interface than its network's.
sudo iptables -t raw -I PREROUTING -i nat64 -j ACCEPT
sudo ip6tables -P FORWARD ACCEPT
sudo tayga -c "$state/tayga.conf"
translated() { printf 'fd00:6464:64::%02x%02x:%02x%02x %s\n' $(tr . ' ' <<< "$1") "$2"; }
sudo mkdir -p /etc/netns/$net
{
  translated 10.231.0.10 hs1.usir.test
  translated 10.231.0.20 hs2.usir.test
  translated 10.231.0.11 turn3478.usir.test
  translated 10.231.0.21 turn3479.usir.test
  echo "::1 localhost"
} | sudo tee /etc/netns/$net/hosts

inside() { sudo --preserve-env=no_proxy,NO_PROXY,SSL_CERT_FILE ip netns exec $net "$@"; }
echo "== the network with only IPv6"
if ! inside curl -s -m 20 --cacert "$SSL_CERT_FILE" https://hs1.usir.test/_matrix/client/versions | cut -c1-60; then
  inside ping -c 2 -W 2 fd00:6464:1::1 || true
  inside ping -c 2 -W 2 fd00:6464:64::10.232.0.1 || true
  inside ping -c 2 -W 2 hs1.usir.test || true
  sudo iptables -t raw -L PREROUTING -v -n | head -12
  sudo iptables -L FORWARD -v -n | head -12
  sudo iptables -L DOCKER-USER -v -n
  sudo ip6tables -L FORWARD -v -n | head
  ip -6 route; ip route; ip -s link show nat64
  exit 1
fi
echo
inside curl -s -m 5 -k https://10.231.0.10/ > /dev/null || echo "no IPv4: $?"

dart compile exe --packages=app/.dart_tool/package_config.json -o "$state/phone" app/test/three_phones/phone.dart
for who in ben all; do
  names='*ben'; [ $who = ben ] || names='*'
  cat > "$state/phone-$who" <<END
#!/bin/sh
case "\${1##*/}" in
  $names) exec ip netns exec $net "$state/phone" "\$@" ;;
  *) exec "$state/phone" "\$@" ;;
esac
END
  chmod +x "$state/phone-$who"
done
compose=(docker compose -f server/deploy/dev/compose.yaml)
walk() { # <title> <phone> <argument...>
  local title=$1 phone=$2 began
  shift 2
  began=$(date -u +%Y-%m-%dT%H:%M:%SZ)
  echo "== $title"
  sudo --preserve-env=no_proxy,NO_PROXY,SSL_CERT_FILE env "PATH=$PATH" python3 tests/e2e/wp8/three_phones \
    --phone "$phone" --library "$USIR_FFI_LIBRARY" "$@" || echo "== it went wrong: $title"
  "${compose[@]}" logs --no-color --no-log-prefix --since "$began" hs1-turn hs2-turn > "$state/turn.log" 2>&1
  python3 - "$state/turn.log" <<'END'
import re, sys
text = open(sys.argv[1], errors="replace").read()
print("allocations:", text.count("ALLOCATE processed, success"), "- refused:", len(re.findall(r"ALLOCATE processed, error", text)))
remote = re.findall(r"remote (\S+?):\d+", text)
print("from the translator:", sum(r.startswith("10.232.0.") for r in remote), "of", len(remote), "sessions")
total = {}
for line in re.findall(r"usage: .*", text):
    for key, value in re.findall(r"\b(rp|rb|sp|sb)=(\d+)", line):
        total[key] = total.get(key, 0) + int(value)
print("through the relays:", total)
print("\n".join(l[:220] for l in text.splitlines() if "usage" in l or "closed" in l)[:900])
END
}
walk "all with IPv4" "$state/phone" --seed 5 --worlds 3 --walks 1 --steps 60 --minutes 6
walk "ben has only IPv6" "$state/phone-ben" --seed 5 --worlds 3 --walks 2 --steps 100 --minutes 8
walk "all have only IPv6" "$state/phone-all" --seed 6 --worlds 3 --walks 2 --steps 100 --minutes 8
