#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Probe what the development container can do with Docker. Re-run it in a new
# container to re-check the findings recorded in README.md:
#
#   1. the Docker daemon runs and images can be pulled from Docker Hub;
#   2. containers on a bridge network reach the internet or not;
#   3. containers on the host network reach allowed hosts through the proxy;
#   4. containers reach each other by DNS alias on a user-defined network;
#   5. Docker networks can emulate NATs: endpoint-independent mapping with
#      port-dependent filtering (default MASQUERADE) and symmetric NAT
#      (MASQUERADE --random-fully).
#
# Usage: tools/dev/probe.sh   (as root in the development container)

set -uo pipefail

IMG=nicolaka/netshoot:v0.14
P=usirprobe
CA=${SSL_CERT_FILE:-/root/.ccr/ca-bundle.crt}
PROXY=${HTTPS_PROXY:-${https_proxy:-}}

pass() { printf 'PASS  %s\n' "$*"; }
fail() { printf 'FAIL  %s\n' "$*"; }
info() { printf 'INFO  %s\n' "$*"; }

cleanup() {
  docker rm -f $P-router $P-s1 $P-s2 $P-client $P-a $P-b >/dev/null 2>&1
  docker network rm $P-lan $P-wan $P-net >/dev/null 2>&1
}
trap cleanup EXIT

# 1. Docker daemon and image pulls -------------------------------------------
if ! docker info >/dev/null 2>&1; then
  if [ "$(id -u)" -eq 0 ] && command -v dockerd >/dev/null 2>&1; then
    nohup dockerd >/tmp/usir-dockerd.log 2>&1 &
    for _ in $(seq 1 30); do docker info >/dev/null 2>&1 && break; sleep 1; done
  fi
fi
if docker info >/dev/null 2>&1; then
  pass "Docker daemon $(docker version -f '{{.Server.Version}}') is running"
else
  fail "Docker daemon is not running"; exit 1
fi
if docker image inspect $IMG >/dev/null 2>&1 || docker pull -q $IMG >/dev/null 2>&1; then
  pass "image $IMG available (pulled from Docker Hub)"
else
  fail "cannot pull $IMG from Docker Hub (rate limited? try again later)"; exit 1
fi
cleanup

# 2. Bridge network egress ----------------------------------------------------
if docker run --rm $IMG curl -sS -m 8 -o /dev/null https://pypi.org/simple/ 2>/dev/null; then
  info "bridge-network containers reach the internet directly"
else
  info "bridge-network containers have no internet access (expected in the dev container)"
fi

# 3. Host network through the proxy ------------------------------------------
if [ -n "$PROXY" ] && [ -f "$CA" ]; then
  if docker run --rm --network host -v "$CA:/ca.crt:ro" $IMG \
    curl -sS -m 15 -o /dev/null --cacert /ca.crt -x "$PROXY" https://pypi.org/simple/pip/; then
    pass "host-network containers reach allowed hosts via the proxy with its CA"
  else
    fail "host-network containers cannot use the proxy"
  fi
else
  info "no proxy configured (not the cloud dev container?): skipping the proxy check"
fi

# 4. Container to container ---------------------------------------------------
docker network create $P-net >/dev/null
docker run -d --name $P-a --network $P-net --network-alias hs1.usir.test $IMG \
  python3 -m http.server 8080 >/dev/null
docker run -d --name $P-b --network $P-net $IMG sleep 120 >/dev/null
sleep 1
if docker exec $P-b curl -sS -m 5 -o /dev/null http://hs1.usir.test:8080/; then
  pass "containers reach each other by DNS alias on a user-defined network"
else
  fail "containers cannot reach each other by alias"
fi

# 5. NAT emulation --------------------------------------------------------------
# Docker 28+ drops traffic routed between bridge networks unless the networks use
# the nat-unprotected gateway mode.
OPT="-o com.docker.network.bridge.gateway_mode_ipv4=nat-unprotected"
docker network create --subnet 10.231.1.0/24 $OPT $P-lan >/dev/null
docker network create --subnet 10.231.2.0/24 $OPT $P-wan >/dev/null
UDPSRV='import socket
s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.bind(("0.0.0.0",3478))
while True:
    d,a=s.recvfrom(100); s.sendto(("%s:%d"%a).encode(),a)'
docker run -d --name $P-s1 --network $P-wan --ip 10.231.2.10 $IMG python3 -c "$UDPSRV" >/dev/null
docker run -d --name $P-s2 --network $P-wan --ip 10.231.2.11 $IMG python3 -c "$UDPSRV" >/dev/null
docker run -d --name $P-router --cap-add NET_ADMIN --sysctl net.ipv4.ip_forward=1 \
  --network $P-wan --ip 10.231.2.2 $IMG sleep 300 >/dev/null
docker network connect --ip 10.231.1.2 $P-lan $P-router
docker run -d --name $P-client --cap-add NET_ADMIN --network $P-lan --ip 10.231.1.10 \
  $IMG sleep 300 >/dev/null
docker exec $P-client ip route replace default via 10.231.1.2
CLIENT='import socket,sys
s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.bind(("0.0.0.0",int(sys.argv[1]))); s.settimeout(3)
seen=[]
for dst in ["10.231.2.10","10.231.2.11"]:
    s.sendto(b"x",(dst,3478)); seen.append(s.recvfrom(100)[0].decode())
print(" ".join(seen))'
sleep 1

docker exec $P-router iptables -t nat -A POSTROUTING -s 10.231.1.0/24 -o eth0 -j MASQUERADE
read -r m1 m2 < <(docker exec $P-client python3 -c "$CLIENT" 40000 2>/dev/null)
if [ -n "${m1:-}" ] && [ "$m1" = "${m2:-}" ]; then
  pass "cone NAT: both servers see the same mapping $m1"
else
  fail "cone NAT: mappings '${m1:-}' '${m2:-}'"
fi

docker exec $P-router sh -c 'iptables -t nat -F POSTROUTING
  iptables -t nat -A POSTROUTING -s 10.231.1.0/24 -o eth0 -j MASQUERADE --random-fully
  conntrack -F >/dev/null 2>&1 || true'
read -r m1 m2 < <(docker exec $P-client python3 -c "$CLIENT" 40001 2>/dev/null)
if [ -n "${m1:-}" ] && [ -n "${m2:-}" ] && [ "$m1" != "$m2" ]; then
  pass "symmetric NAT: per-destination mappings $m1 and $m2"
else
  fail "symmetric NAT: mappings '${m1:-}' '${m2:-}'"
fi

docker exec $P-router sh -c 'iptables -t nat -F POSTROUTING
  iptables -t nat -A POSTROUTING -s 10.231.1.0/24 -o eth0 -j MASQUERADE
  conntrack -F >/dev/null 2>&1 || true'
docker exec -d $P-client python3 -c 'import socket
s=socket.socket(socket.AF_INET,socket.SOCK_DGRAM); s.bind(("0.0.0.0",40002))
s.sendto(b"x",("10.231.2.10",3478)); s.settimeout(4)
try:
    while True: open("/tmp/in.log","a").write("%s:%d\n" % s.recvfrom(100)[1])
except Exception: pass'
sleep 1
docker exec $P-s2 python3 -c 'import socket
socket.socket(socket.AF_INET,socket.SOCK_DGRAM).sendto(b"u",("10.231.2.2",40002))'
sleep 4
received=$(docker exec $P-client cat /tmp/in.log 2>/dev/null | tr '\n' ' ')
if [ "$received" = "10.231.2.10:3478 " ]; then
  pass "filtering: an unsolicited packet from another host is dropped (port-restricted)"
else
  fail "filtering: client received '$received'"
fi
