#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Three phones in a bad network: try/badnet.sh <name> <steps> <netem of each direction...>
# Each person's phones are in a network of their own; what goes to them and what comes from
# them is late, lost or slow.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
. tests/e2e/wp8/servers.sh
name=$1 steps=$2
shift 2
echo "10.231.0.11 turn3478.usir.test
10.231.0.21 turn3479.usir.test" | sudo tee -a /etc/hosts > /dev/null
sudo modprobe sch_netem 2> /dev/null ||
  { sudo apt-get update -q > /dev/null && sudo apt-get install -y -q "linux-modules-extra-$(uname -r)" > /dev/null && sudo modprobe sch_netem; }
sudo sysctl -qw net.ipv4.ip_forward=1
for way in -s -d; do sudo iptables -I DOCKER-USER $way 10.233.0.0/16 -j ACCEPT; done
# Docker drops what comes for a container from another interface than its network's, and
# gives what a container sends to others the address of this machine.
sudo iptables -t raw -I PREROUTING -s 10.233.0.0/16 -j ACCEPT
sudo iptables -t nat -I POSTROUTING -d 10.233.0.0/16 -j ACCEPT
at=0
for who in ada ben cleo dora; do
  at=$((at + 1))
  sudo ip netns add $who
  sudo ip link add out-$who type veth peer name in netns $who
  sudo ip addr add 10.233.$at.1/24 dev out-$who
  sudo ip link set out-$who up
  sudo ip -n $who addr add 10.233.$at.2/24 dev in
  sudo ip -n $who link set in up
  sudo ip -n $who link set lo up
  sudo ip -n $who route add default via 10.233.$at.1
  sudo mkdir -p /etc/netns/$who
  {
    echo "127.0.0.1 localhost"
    echo "10.231.0.10 hs1.usir.test"
    echo "10.231.0.20 hs2.usir.test"
    echo "10.231.0.11 turn3478.usir.test"
    echo "10.231.0.21 turn3479.usir.test"
  } | sudo tee /etc/netns/$who/hosts > /dev/null
done
state="$(mktemp -d)"
dart compile exe --packages=app/.dart_tool/package_config.json -o "$state/program" app/test/three_phones/phone.dart
cat > "$state/phone" <<END
#!/bin/sh
exec ip netns exec "\${1##*/}" "$state/program" "\$@"
END
chmod +x "$state/phone"
sudo ip netns exec ada curl -s -m 20 --cacert "$SSL_CERT_FILE" https://hs1.usir.test/_matrix/client/versions | cut -c1-60
echo
# It goes on well for a short time, and then as bad as it was said.
sed -i 's/^PATIENCE = 60/PATIENCE = 400/' tests/e2e/wp8/three_phones/phones.py
sed -i 's/^SETTLES_IN = 240/SETTLES_IN = 1500/; s/time.monotonic() + 120$/time.monotonic() + 1500/; s/_look_at_answers(60)/_look_at_answers(600)/' tests/e2e/wp8/three_phones/walk.py
if [ "$name" != far ] && [ "$name" != near ]; then
  # A file of 20 MB would take a quarter of an hour.
  sed -i 's/"large file": [13]}/"large file": 0}/; s/60_000, 4_000_000/60_000, 500_000/' tests/e2e/wp8/three_phones/walk.py
fi
git diff --stat
sudo --preserve-env=no_proxy,NO_PROXY,SSL_CERT_FILE env "PATH=$PATH" python3 try/measure.py \
  --phone "$state/phone" --library "$USIR_FFI_LIBRARY" --name "$name" --steps "$steps" "$@"
