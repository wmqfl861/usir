#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Verification 02, the part in container networks: builds the networks of
# one case in network namespaces, starts two coturn servers and the
# signaling relay on the "internet", runs the trials and tears it all down.
# Needs root (network namespaces, iptables), iproute2 and coturn.
#
#   lab.sh CASE [TRIALS]      e.g. lab.sh cone-cone 30
#   lab.sh all [TRIALS]       every case below
#   lab.sh chats CASE         two whole chat engines instead (src/chats.rs)
#
# A case is <side a>-<side b>, each one of:
#   public     no NAT, a public address of its own
#   cone       NAT that keeps the port for every destination and lets in
#              only what answers a destination (Linux MASQUERADE: port-
#              restricted cone, endpoint-independent mapping)
#   fullcone   the same, and any host may send to a mapped port
#   symmetric  NAT with a new random port for every destination
#              (MASQUERADE --random-fully: endpoint-dependent mapping)
#   udpblocked a cone NAT that drops all outgoing UDP: TCP to the relay only
#   cgnat      a cone NAT behind another cone NAT (a carrier's)
# and the case samelan: both phones behind one cone NAT, on the same LAN.
#
# Every NAT drops what comes from the internet unasked, as a home router's
# firewall does, instead of answering with ICMP (NAT_FIREWALL=0 turns that
# off; see README.md for what then goes wrong).
#
# Every access link (a NAT or public phone to the internet) delays each way
# by DELAY_MS (default 25), so a direct path between two phones has a round
# trip of 4 x DELAY_MS. The container's kernel has no netem, so a link with
# delay is a pair of TAP devices with delaylink.py in between. Results go to
# results/<case>.jsonl, one line per trial; RUN_ID tags them.
#
# The cases of `chats`, both phones behind a cone NAT each and writing twice a
# second for SECONDS_LONG (default 60); what happens, happens to the networks
# of phone a after 15 seconds. They ask the server for news every SERVER_MS
# (default 200), which the signaling between them waits for too:
#   steady      nothing
#   loss-N      N percent of the packets are lost on both access links, from the
#               beginning on
#   slow        300 kbit/s, and up to 100 ms of jitter, from the beginning on
#   roam        from the Wi-Fi to mobile data; the system tells the app, and the
#               server can be reached again after a second
#   address     the router gets another address from its provider, and nobody
#               tells the app
#   tunnel-N    no network for N seconds; the system tells the app
#   dead-N      the same, and the system does not notice
#   files       nothing, on links as LINK_STATE says; phone a sends the files of
#               FILES_KB at the beginning: sizes in KB, default 4096, and 24x150
#               is 24 of 150 KB each
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
BIN=${NATLAB_BIN:-$HERE/../../../target/release/spike-wp5-natlab}
DELAY_MS=${DELAY_MS:-25}
NAT_FIREWALL=${NAT_FIREWALL:-1}
RESULTS=${RESULTS:-$HERE/results}
export SERVER_MS=${SERVER_MS:-200} FILES_KB=${FILES_KB:-}
WORK=$(mktemp -d)
CASES="public-public cone-cone fullcone-symmetric cone-symmetric symmetric-symmetric public-symmetric samelan udpblocked-cone cgnat-cone cgnat-symmetric"

# The "internet": servers and public addresses in 198.51.100.0/24 (TEST-NET-2).
NET=198.51.100
TURN_A=$NET.10    # side a's server: STUN and TURN
TURN_B=$NET.11    # side b's server
SIGNAL=$NET.20    # the signaling relay, standing in for both Matrix servers;
                  # with `chats`, where the files go on the way through them

ns() { ip netns exec "$@"; }

lab_namespaces() { ip netns list | awk '{print $1}' | grep '^lab-' || true; }

# Stops every process in the lab's namespaces (coturn, the relay, the
# phones, the delay links) and deletes the namespaces.
teardown() {
  local n pids
  for signal in TERM KILL; do
    pids=$(for n in $(lab_namespaces); do ip netns pids "$n"; done | sort -u)
    [ -z "$pids" ] && break
    kill -s "$signal" $pids 2>/dev/null || true
    sleep 0.5
  done
  for n in $(lab_namespaces); do ip netns del "$n"; done
}

cleanup() {
  set +e
  teardown
  if [ -n "${KEEP_LOGS:-}" ]; then echo "logs in $WORK" >&2; else rm -rf "$WORK"; fi
}
trap cleanup EXIT

internet() {
  ip netns add lab-wan
  ns lab-wan ip link set lo up
  ns lab-wan ip link add br0 type bridge
  ns lab-wan ip link set br0 up
  for addr in $TURN_A $TURN_B $SIGNAL; do ns lab-wan ip addr add "$addr/24" dev br0; done
}

# link <namespace> <device> <address/24 on the internet>: a link from the
# namespace to the internet's bridge, delayed both ways by DELAY_MS.
link() {
  local peer="w-$2"
  if [ "$DELAY_MS" = 0 ]; then
    ip link add "$2" type veth peer name "$peer"
    ip link set "$2" netns "$1"
    ip link set "$peer" netns lab-wan
  else
    echo "${LINK_STATE:-}" >"$WORK/state-$2"
    python3 "$HERE/delaylink.py" "$1" "$2" lab-wan "$peer" "$DELAY_MS" "$WORK/state-$2" >"$WORK/link-$2" &
    for _ in $(seq 50); do
      grep -q ready "$WORK/link-$2" 2>/dev/null && break
      sleep 0.1
    done
    grep -q ready "$WORK/link-$2" || { echo "the link $2 did not come up" >&2; return 1; }
  fi
  ns lab-wan ip link set "$peer" master br0 up
  ns "$1" ip addr add "$3" dev "$2"
  ns "$1" ip link set "$2" up
}

# lan <router ns> <router dev> <router addr> <phone ns> <phone dev> <phone addr>
lan() {
  ip link add "$5" type veth peer name "$2"
  ip link set "$5" netns "$4"
  ip link set "$2" netns "$1"
  ns "$1" ip addr add "$3/24" dev "$2"
  ns "$1" ip link set "$2" up
  ns "$4" ip addr add "$6/24" dev "$5"
  ns "$4" ip link set "$5" up
  ns "$4" ip route add default via "$3"
}

# nat <namespace> <outside dev> <inside phone address> <kind>
nat() {
  ns "$1" sysctl -qw net.ipv4.ip_forward=1
  case "$4" in
    cone|udpblocked)
      ns "$1" iptables -t nat -A POSTROUTING -o "$2" -j MASQUERADE ;;
    fullcone)
      ns "$1" iptables -t nat -A POSTROUTING -o "$2" -j MASQUERADE
      ns "$1" iptables -t nat -A PREROUTING -i "$2" -p udp -j DNAT --to-destination "$3" ;;
    symmetric)
      ns "$1" iptables -t nat -A POSTROUTING -o "$2" -j MASQUERADE --random-fully ;;
  esac
  if [ "$4" = udpblocked ]; then
    ns "$1" iptables -A FORWARD -o "$2" -p udp -j DROP
  fi
  # Unasked packets from the internet are dropped before conntrack keeps
  # them, so they neither answer with ICMP nor take the port that a later
  # mapping to the same remote address wants.
  if [ "$NAT_FIREWALL" = 1 ]; then
    ns "$1" iptables -A INPUT -i "$2" -m conntrack --ctstate NEW,INVALID -j DROP
  fi
}

# side <a|b> <kind>: the phone lab-phone-<a|b>, and its NATs.
side() {
  local s=$1 kind=$2 n
  n=$([ "$s" = a ] && echo 1 || echo 2)
  ip netns add "lab-phone-$s"
  ns "lab-phone-$s" ip link set lo up
  case "$kind" in
    public)
      link "lab-phone-$s" "p$s" "$NET.20$n/24" ;;
    cgnat)
      # The carrier's NAT on the internet, the home NAT behind it.
      ip netns add "lab-cgn-$s"; ns "lab-cgn-$s" ip link set lo up
      ip netns add "lab-nat-$s"; ns "lab-nat-$s" ip link set lo up
      link "lab-cgn-$s" "c$s" "$NET.10$n/24"
      lan "lab-cgn-$s" "cl$s" "100.64.$n.1" "lab-nat-$s" "n$s" "100.64.$n.2"
      nat "lab-cgn-$s" "c$s" "100.64.$n.2" cone
      lan "lab-nat-$s" "nl$s" "10.0.$n.1" "lab-phone-$s" "p$s" "10.0.$n.2"
      nat "lab-nat-$s" "n$s" "10.0.$n.2" cone ;;
    *)
      ip netns add "lab-nat-$s"; ns "lab-nat-$s" ip link set lo up
      link "lab-nat-$s" "n$s" "$NET.10$n/24"
      lan "lab-nat-$s" "nl$s" "10.0.$n.1" "lab-phone-$s" "p$s" "10.0.$n.2"
      nat "lab-nat-$s" "n$s" "10.0.$n.2" "$kind" ;;
  esac
}

# Both phones on one LAN behind one cone NAT.
samelan() {
  ip netns add lab-nat-a; ns lab-nat-a ip link set lo up
  link lab-nat-a na "$NET.101/24"
  ns lab-nat-a ip link add brl type bridge
  ns lab-nat-a ip addr add 10.0.1.1/24 dev brl
  ns lab-nat-a ip link set brl up
  for s in a b; do
    local addr; addr=$([ "$s" = a ] && echo 10.0.1.2 || echo 10.0.1.3)
    ip netns add "lab-phone-$s"; ns "lab-phone-$s" ip link set lo up
    ip link add "p$s" type veth peer name "l$s"
    ip link set "p$s" netns "lab-phone-$s"
    ip link set "l$s" netns lab-nat-a
    ns lab-nat-a ip link set "l$s" master brl up
    ns "lab-phone-$s" ip addr add "$addr/24" dev "p$s"
    ns "lab-phone-$s" ip link set "p$s" up
    ns "lab-phone-$s" ip route add default via 10.0.1.1
  done
  nat lab-nat-a na 10.0.1.2 cone
}

# turn <address> <secret> <first relay port>: a coturn configured as an
# installed server's (server/deploy/coturn/turnserver.conf), except that the
# lab's "internet", 198.51.100.0/24, is a peer range it relays to.
turn() {
  cat > "$WORK/turn-$1.conf" <<EOF
listening-ip=$1
relay-ip=$1
listening-port=3478
use-auth-secret
static-auth-secret=$2
realm=lab.usir.test
fingerprint
stale-nonce=600
no-tcp-relay
min-port=$3
max-port=$(($3 + 799))
user-quota=${TURN_USER_QUOTA:-12}
total-quota=1200
no-tls
no-dtls
no-cli
no-software-attribute
no-rfc5780
no-multicast-peers
denied-peer-ip=0.0.0.0-0.255.255.255
denied-peer-ip=10.0.0.0-10.255.255.255
denied-peer-ip=100.64.0.0-100.127.255.255
denied-peer-ip=127.0.0.0-127.255.255.255
denied-peer-ip=169.254.0.0-169.254.255.255
denied-peer-ip=172.16.0.0-172.31.255.255
denied-peer-ip=192.0.0.0-192.0.0.255
denied-peer-ip=192.0.2.0-192.0.2.255
denied-peer-ip=192.168.0.0-192.168.255.255
denied-peer-ip=198.18.0.0-198.19.255.255
denied-peer-ip=203.0.113.0-203.0.113.255
denied-peer-ip=240.0.0.0-255.255.255.255
simple-log
${TURN_VERBOSE:+verbose}
log-file=$WORK/turn-$1.log
EOF
  ns lab-wan turnserver -c "$WORK/turn-$1.conf" >/dev/null 2>&1 &
}

# credentials <secret>: a TURN user name and password for an hour (the REST
# API scheme that coturn's use-auth-secret and the servers' module use).
credentials() {
  python3 - "$1" <<'EOF'
import base64, hashlib, hmac, sys, time
user = f"{int(time.time()) + 3600}:lab"
password = base64.b64encode(hmac.new(sys.argv[1].encode(), user.encode(), hashlib.sha1).digest()).decode()
print(user, password)
EOF
}

ice() { # ice <server address> <secret>
  local user password
  read -r user password < <(credentials "$2")
  printf '[{"urls":["stun:%s:3478"],"username":"","credential":""},{"urls":["turn:%s:3478?transport=udp","turn:%s:3478?transport=tcp"],"username":"%s","credential":"%s"}]' \
    "$1" "$1" "$1" "$user" "$password"
}

wait_port() { # wait_port <namespace> <address> <port>
  for _ in $(seq 50); do
    if ns "$1" bash -c "exec 3<>/dev/tcp/$2/$3" 2>/dev/null; then return 0; fi
    sleep 0.1
  done
  echo "nothing listens on $2:$3" >&2
  return 1
}

run_case() { # run_case <case> <trials>
  local case=$1 trials=$2
  teardown
  internet
  if [ "$case" = samelan ]; then
    samelan
  else
    side a "${case%%-*}"
    side b "${case#*-}"
  fi
  local secret_a secret_b
  secret_a=$(head -c 24 /dev/urandom | base64)
  secret_b=$(head -c 24 /dev/urandom | base64)
  turn "$TURN_A" "$secret_a" 49160
  turn "$TURN_B" "$secret_b" 50000
  ns lab-wan "$BIN" relay "$SIGNAL:7000" &
  wait_port lab-wan "$TURN_A" 3478
  wait_port lab-wan "$TURN_B" 3478
  wait_port lab-wan "$SIGNAL" 7000
  ns lab-phone-b "$BIN" answer bob "$SIGNAL:7000" "$(ice "$TURN_B" "$secret_b")" 2>"$WORK/answer-$case.log" &
  sleep 1
  mkdir -p "$RESULTS"
  echo "== $case: $trials trials" >&2
  ns lab-phone-a "$BIN" offer alice bob "$SIGNAL:7000" "$(ice "$TURN_A" "$secret_a")" \
    "${RUN_ID:+$RUN_ID/}$case" "$trials" "$RESULTS/$case.jsonl" >/dev/null 2>"$WORK/offer-$case.log"
  teardown
  wait 2>/dev/null || true
}

# mobile: the second network of phone a, which it does not use yet: mobile
# data, behind the NAT of a carrier.
mobile() {
  ip netns add lab-nat-m; ns lab-nat-m ip link set lo up
  link lab-nat-m nm "$NET.111/24"
  ip link add cell type veth peer name nlm
  ip link set cell netns lab-phone-a
  ip link set nlm netns lab-nat-m
  ns lab-nat-m ip addr add 10.0.3.1/24 dev nlm
  ns lab-nat-m ip link set nlm up
  ns lab-phone-a ip addr add 10.0.3.2/24 dev cell
  nat lab-nat-m nm 10.0.3.2 symmetric
}

# plan <case> <ice of a> <ice of b>: what `natlab chats` does, as JSON.
plan() {
  python3 - "$1" "$2" "$3" "$WORK" "${SECONDS_LONG:-60}" "$SIGNAL" <<'EOF'
import json, os, sys
case, ice_a, ice_b, work, seconds, server = sys.argv[1:7]
name, _, number = case.partition("-")
inside = lambda namespace, command: f"ip netns exec {namespace} {command}"
phone = lambda command: inside("lab-phone-a", command)
steps = []
if name == "roam":
    steps = [
        {"at_ms": 15000, "run": phone("ip link set pa down"), "server": False, "tell": "none"},
        {"at_ms": 15200, "run": phone("ip link set cell up") + "; " + phone("ip route add default via 10.0.3.1")},
        {"at_ms": 15500, "tell": "cellular"},
        {"at_ms": 16000, "server": True},
    ]
elif name == "address":
    nat = lambda command: inside("lab-nat-a", command)
    change = [nat("ip addr del 198.51.100.101/24 dev na"), nat("ip addr add 198.51.100.121/24 dev na")]
    steps = [{"at_ms": 15000, "run": "; ".join(change)}]
elif name in ("tunnel", "dead"):
    down, up = (f"echo '{state}' > {work}/state-na" for state in ("down=1", ""))
    told = name == "tunnel"
    steps = [
        {"at_ms": 15000, "run": down, "server": False, **({"tell": "none"} if told else {})},
        {"at_ms": 15000 + int(number) * 1000, "run": up, "server": True, **({"tell": "wifi"} if told else {})},
    ]
elif name not in ("steady", "loss", "slow", "files"):
    sys.exit(f"unknown case {case}")
files = []
for word in os.environ["FILES_KB"].split():
    count, _, size = word.rpartition("x")
    files += [int(size)] * int(count or 1)
print(json.dumps({
    "phones": [
        {"namespace": "lab-phone-a", "ice": json.loads(ice_a)},
        {"namespace": "lab-phone-b", "ice": json.loads(ice_b)},
    ],
    "seconds": int(seconds), "every_ms": 500,
    "server_ms": int(os.environ["SERVER_MS"]), "steps": steps,
    "file_server": {"namespace": "lab-wan", "address": f"{server}:8008"}, "files_kb": files,
}))
EOF
}

run_chats() { # run_chats <case>
  local case=$1 secret_a secret_b
  teardown
  case "$case" in
    loss-*) LINK_STATE="loss=${case#loss-}" ;;
    slow) LINK_STATE="rate=300 jitter=100" ;;
    files) FILES_KB=${FILES_KB:-4096} ;;
    *) LINK_STATE="" ;;
  esac
  internet
  side a cone
  side b cone
  mobile
  secret_a=$(head -c 24 /dev/urandom | base64)
  secret_b=$(head -c 24 /dev/urandom | base64)
  turn "$TURN_A" "$secret_a" 49160
  turn "$TURN_B" "$secret_b" 50000
  wait_port lab-wan "$TURN_A" 3478
  wait_port lab-wan "$TURN_B" 3478
  mkdir -p "$RESULTS"
  echo "== chats, $case" >&2
  "$BIN" chats "${RUN_ID:+$RUN_ID/}$case" "$(plan "$case" "$(ice "$TURN_A" "$secret_a")" "$(ice "$TURN_B" "$secret_b")")" \
    "$RESULTS/chats.jsonl" 2>"$WORK/chats-$case.log" || { tail -20 "$WORK/chats-$case.log" >&2; return 1; }
  teardown
  wait 2>/dev/null || true
}

main() {
  local case=${1:?case, all or chats} trials=${2:-20}
  if [ "$case" = chats ]; then
    run_chats "${2:?the case}"
  elif [ "$case" = all ]; then
    for c in $CASES; do run_case "$c" "$trials"; done
  else
    run_case "$case" "$trials"
  fi
}

main "$@"
