#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Acceptance of the one-click install: two fresh Ubuntu machines, each installed
# with the one command of server/deploy/README.md, federate with each other, and
# from outside only what should be open can be reached. The first is the official
# server, with the community directory (docs/adr/0024-official-directory.md), which
# the second uses as well, and the website (docs/adr/0025-official-website.md), whose
# operator then puts something on it. Then the second server moves to a third fresh
# machine from its backup, and the first comes back from one on its own machine,
# goes on without its directory and with the website under its own name, and at last
# with the directory again and without a website.
#
#   tests/e2e/wp1/two_servers.sh [--systems "ubuntu:24.04 ubuntu:24.04"] [--keep]
#
# A machine is a container with systemd as its first process and only what a new
# server has: no Docker, no age, no source. The command is the documented one:
# curl fetches install.sh, which fetches the source, installs Docker from Docker's
# apt repository, pulls and builds the images, has a certificate issued and checks
# itself. Three things around the machines are stand-ins, all in one container
# ("internet"), which the test's network finds under their names:
#
# - raw.githubusercontent.com, api.github.com and codeload.github.com hand out this
#   checkout, uncommitted changes of tracked files included, as the branch main;
# - acme-v02.api.letsencrypt.org is the ACME server in Caddy, whose certificates come
#   from a root made for this run. Like Let's Encrypt it connects to the domain's
#   ports 80 and 443 before it issues one. So is acme-staging-v02, where Caddy tries
#   again when it did not get one. The machines trust this root: it is in
#   their CA bundle, and their container runtime puts that bundle into every
#   container (trust_the_test_root below). No file of the product is changed;
# - the addresses are public ones, as Synapse and coturn refuse to connect to private
#   and documentation addresses: 44.128.0.0/16 belongs to the network of the radio
#   amateurs, which keeps it for tests and never routes it.
#
# What a phone or another computer would do comes from two_servers.py, in a container
# of its own on that network. Both machines pull their images through mirror.gcr.io.
#
# --systems: the images of the first and the second machine; the third is like the
# second. install.sh supports debian:12, debian:13, ubuntu:22.04 and ubuntu:24.04.
# --keep: leave everything running at the end, for a look at it; the next run clears it.
#
# Needs Docker with privileged containers, about 20 GB of disk and 15 minutes, of which
# compiling the directory takes the first machine a few. Behind
# a proxy that re-terminates TLS, USIR_BUILD_CA names its CA bundle, as for
# install.sh. It prints no secret. Exit status 0 when all of it held.

set -euo pipefail
umask 077

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
root=$(cd "$here/../../.." && pwd)
systems=(ubuntu:24.04 ubuntu:24.04)
keep=0
while [ $# -gt 0 ]; do
  case $1 in
    --systems) read -r -a systems <<<"${2:?--systems \"<image> <image>\"}" && shift ;;
    --keep) keep=1 ;;
    *) echo "usage: two_servers.sh [--systems \"<image> <image>\"] [--keep]" >&2 && exit 2 ;;
  esac
  shift
done
[ "${#systems[@]}" = 2 ] || { echo "--systems wants two images" >&2 && exit 2; }

name=usir-two-servers
subnet=44.128.7.0/24
hs1=hs1.usir.test hs2=hs2.usir.test directory=directory.usir.test site=www.usir.test
# What README.md of server/deploy gives as the least, for the second and the third
# machine: one core and 2 GB of memory. No swap.
least=(--cpus 1 --memory 2g --memory-swap 2g)
synapse_image=$(sed -n 's/^FROM \([^ ]*\).*/\1/p' "$root/server/deploy/synapse/Dockerfile")
caddy_image=$(sed -n 's/^ *image: \(caddy:[^ ]*\)$/\1/p' "$root/server/deploy/compose.yaml")
# The newest version, which every server asks for once a day.
release_file=$(sed -n 's/^RELEASE_FILE=//p' "$root/server/deploy/install.sh")
work=$(mktemp -d /tmp/usir-two-servers.XXXXXX)
raw=$work/internet/raw/wmqfl861/usir/main
started=$SECONDS

say() { printf '%4d s  %s\n' "$((SECONDS - started))" "$*"; }
fail() {
  printf '没通过 %s\n' "$*" >&2
  exit 1
}

clear_away() {
  local -a left
  mapfile -t left < <(docker ps -aq --filter "label=$name")
  [ "${#left[@]}" = 0 ] || docker rm -f -v "${left[@]}" >/dev/null
  docker network rm "$name" >/dev/null 2>&1 || true
}

finish() {
  local status=$?
  if [ "$status" != 0 ]; then diagnose; fi
  if [ "$keep" = 1 ]; then
    echo "留着没有清理：docker ps --filter label=$name，$work"
  else
    clear_away
    rm -rf "$work"
  fi
}

# What went wrong on the machines. Their logs hold no addresses, names or tokens
# (bin/selfcheck checks that), but the installs' output holds the invite codes and the
# login link: of that, only what comes before them.
diagnose() {
  local machine log
  for log in "$work"/out/*.txt; do
    [ -f "$log" ] || continue
    printf '\n---- %s\n' "$(basename "$log")" >&2
    sed '/^第一批邀请码/,$d; /^后台的登录链接/,$d' "$log" | tail -n 40 >&2
  done
  for machine in $(docker ps --filter "label=$name=machine" --format '{{.Names}}'); do
    printf '\n---- %s\n' "$machine" >&2
    docker exec "$machine" sh -c '
      cd /opt/usir 2>/dev/null || exit 0
      docker compose ps
      docker compose logs --no-color --no-log-prefix --tail 30 synapse ingress port443 turn
      docker compose logs --no-color --no-log-prefix --tail 30 directory directory-db' >&2 || true
  done
}

# ---- The stand-ins --------------------------------------------------------------

start_internet() {
  local sha file site=$work/internet
  # A commit of this checkout with its uncommitted changes, on no branch.
  sha=$(git -C "$root" -c user.name=usir -c user.email=usir@usir.test stash create)
  sha=${sha:-$(git -C "$root" rev-parse HEAD)}
  mkdir -p "$site"/{api/repos/wmqfl861/usir/commits,codeload/wmqfl861/usir/tar.gz}
  for file in server/deploy/install.sh "$release_file"; do
    mkdir -p "$raw/$(dirname "$file")"
    git -C "$root" show "$sha:$file" >"$raw/$file"
  done
  echo "$sha" >"$site/api/repos/wmqfl861/usir/commits/main"
  git -C "$root" archive --format=tar.gz --prefix="usir-$sha/" -o "$site/codeload/wmqfl861/usir/tar.gz/$sha" "$sha"
  cat >"$site/Caddyfile" <<'EOF'
{
	admin off
	skip_install_trust
	log {
		level ERROR
	}
}
acme-v02.api.letsencrypt.org, acme-staging-v02.api.letsencrypt.org {
	tls internal
	rewrite /directory /acme/local/directory
	acme_server
}
raw.githubusercontent.com {
	tls internal
	root /srv/raw
	file_server
}
api.github.com {
	tls internal
	root /srv/api
	file_server
}
codeload.github.com {
	tls internal
	root /srv/codeload
	file_server
}
EOF
  chmod -R a+rX "$site"
  docker run -d --name "$name-internet" --label "$name=internet" \
    --network "$name" --ip 44.128.7.2 \
    --network-alias raw.githubusercontent.com --network-alias api.github.com \
    --network-alias codeload.github.com --network-alias acme-v02.api.letsencrypt.org \
    --network-alias acme-staging-v02.api.letsencrypt.org \
    -v "$site/Caddyfile:/etc/caddy/Caddyfile:ro" -v "$site:/srv:ro" "$caddy_image" >/dev/null
  local authority=/data/caddy/pki/authorities/local/root.crt
  for _ in $(seq 60); do
    if docker cp -q "$name-internet:$authority" "$work/root.crt" 2>/dev/null; then
      chmod a+r "$work/root.crt"
      return 0
    fi
    sleep 0.5
  done
  docker logs "$name-internet" >&2
  fail "替身没有启动起来"
}

# ---- The machines -----------------------------------------------------------------

# What a new server has: systemd, curl, sudo and the usual tools.
build_machine() {
  docker build -q -t "$name:${1//[:\/]/-}" - >/dev/null <<EOF
FROM $1
RUN apt-get update -qq \\
 && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \\
      systemd systemd-sysv dbus ca-certificates curl iproute2 openssl sudo >/dev/null \\
 && rm -rf /var/lib/apt/lists/*
STOPSIGNAL SIGRTMIN+3
CMD ["/sbin/init"]
EOF
}

# start_machine MACHINE SYSTEM "NAME..." ADDRESS [LIMITS...]
start_machine() {
  local machine=$name-$1 host
  local -a names=()
  for host in $3; do names+=(--network-alias "$host"); done
  # A cgroup namespace of its own: systemd manages it, and the machine's limits hold for
  # its containers too. Docker's own files are on volumes: its overlay filesystem does
  # not work on another one.
  docker run -d --name "$machine" --label "$name=machine" --hostname "$1" \
    --privileged --cgroupns private --tmpfs /run --tmpfs /run/lock "${@:5}" \
    -v /var/lib/docker -v /var/lib/containerd \
    --network "$name" --ip "$4" "${names[@]}" "$name:${2//[:\/]/-}" >/dev/null
  local state=""
  for _ in $(seq 60); do
    state=$(docker exec "$machine" systemctl is-system-running 2>/dev/null || true)
    case $state in running | degraded) break ;; esac
    sleep 1
  done
  case $state in
    running | degraded) ;;
    *) fail "$1 没有启动起来：$state" ;;
  esac
  trust_the_test_root "$machine"
}

# The machine trusts the root of the stand-ins (and the proxy's, where there is one),
# and shows its CA bundle to its containers: Docker, which install.sh is about to
# install, starts them with a runc that adds the mount.
trust_the_test_root() {
  docker exec -i "$1" sh -c 'cat >/usr/local/share/ca-certificates/two-servers.crt' <"$work/root.crt"
  if [ -n "${USIR_BUILD_CA:-}" ]; then
    docker exec -i "$1" sh -c 'cat >/usr/local/share/ca-certificates/proxy.crt' <"$USIR_BUILD_CA"
  fi
  docker exec -i "$1" sh -c 'cat >/usr/local/sbin/runc-with-ca && chmod 0755 /usr/local/sbin/runc-with-ca' <<'EOF'
#!/bin/sh
previous=""
for argument; do
  if [ "$previous" = --bundle ]; then
    sed -i 's#"mounts":\[#&{"destination":"/etc/ssl/certs/ca-certificates.crt","type":"bind","source":"/etc/ssl/certs/ca-certificates.crt","options":["rbind","ro"]},#' \
      "$argument/config.json"
  fi
  previous=$argument
done
exec runc "$@"
EOF
  docker exec -i "$1" sh -c 'mkdir -p /etc/docker && cat >/etc/docker/daemon.json' <<'EOF'
{
  "registry-mirrors": ["https://mirror.gcr.io"],
  "default-runtime": "runc-with-ca",
  "runtimes": {"runc-with-ca": {"path": "/usr/local/sbin/runc-with-ca"}}
}
EOF
  docker exec "$1" update-ca-certificates >/dev/null 2>&1
}

# run_install MACHINE OPTIONS...: the documented command, as an operator types it.
run_install() {
  local machine=$1 status=0
  shift
  docker exec -w /root -e CA="${USIR_BUILD_CA:+/usr/local/share/ca-certificates/proxy.crt}" \
    "$name-$machine" sh -c '
      curl -fsSLO https://raw.githubusercontent.com/wmqfl861/usir/main/server/deploy/install.sh &&
      sudo USIR_BUILD_CA="$CA" bash install.sh "$@"' sh "$@" \
    >"$work/out/$machine.txt" 2>&1 || status=$?
  return "$status"
}

# ---- Outside ----------------------------------------------------------------------

# outside STEP [ADDRESS]: a step of two_servers.py. What the steps pass on, access
# tokens included, stays in $work.
outside() {
  docker run --rm -i --label "$name=outside" --network "$name" --ip "${2:-44.128.7.21}" \
    -e PYTHONDONTWRITEBYTECODE=1 -v "$here:/e2e:ro" -v "$work/root.crt:/root.crt:ro" \
    -v "$work/out:/out:ro" --entrypoint python "$synapse_image" \
    /e2e/two_servers.py "$1" --ca /root.crt "$hs1" "$hs2" "$directory" "$site" \
    <"$work/state.json" >"$work/state.new" || fail "从外面做的这一步没有通过：$1（见上面）"
  mv "$work/state.new" "$work/state.json"
}

# check_again MACHINE...: the self-check once more, now that people have used the servers,
# what the database logs of an error, and whether the memory was enough.
check_again() {
  local machine killed log
  for machine in "$@"; do
    docker exec "$name-$machine" /opt/usir/bin/selfcheck >"$work/out/$machine-again.txt" 2>&1 ||
      fail "用过以后 $machine 的自检没有通过"
    if [ "$machine" = m1 ]; then log="目录找得到这台服务器上架的社群"; else log="连得上社群目录"; fi
    grep -qx "通过  $log" "$work/out/$machine-again.txt" || fail "$machine 的自检没有说$log"
    grep -q '^通过  版本：.*，是最新的$' "$work/out/$machine-again.txt" ||
      fail "$machine 的自检没有说这是不是最新的版本"
    # Its kind only: the statement and the values in it can be anyone's.
    log=$work/out/$machine-database.txt
    docker exec -w /opt/usir "$name-$machine" sh -c '
      docker compose exec -T db psql -U synapse -c "SELECT 1/0, $1" >/dev/null 2>&1
      docker compose logs --no-color --no-log-prefix db' sh "'a value'" >"$log" 2>&1
    grep -q 'ERROR:  division by zero' "$log" || fail "$machine 的数据库没有记下出错的语句是什么错误"
    ! grep -qE 'a value|STATEMENT:|DETAIL:' "$log" || fail "$machine 的数据库日志里有语句或者里面的值"
    # Synapse writes out a request that is no JSON, tokens and messages included.
    log=$work/out/$machine-synapse.txt
    docker exec -w /opt/usir "$name-$machine" sh -c '
      curl -s -o /dev/null -d "{\"token\": \"a value" http://127.0.0.1:8008/_matrix/client/v3/login
      docker compose logs --no-color --no-log-prefix synapse' >"$log" 2>&1
    grep -q 'Unable to parse JSON from POST .*<content>' "$log" || fail "$machine 的 Synapse 没有记下写坏的请求"
    ! grep -q 'a value' "$log" || fail "$machine 的 Synapse 日志里有请求的内容"
    # cgroup v2, else v1
    killed=$(docker exec "$name-$machine" sh -c \
      'cat /sys/fs/cgroup/memory.events 2>/dev/null || cat /sys/fs/cgroup/memory/memory.oom_control' |
      awk '$1 == "oom_kill" {print $2}')
    [ "$killed" = 0 ] || fail "$machine 的内存不够，有 ${killed:-?} 个进程被杀掉"
  done
  printf '        通过  %s\n' "用过以后自检仍然全部通过：数据库和日志里没有手机和另一台服务器的地址；数据库出错和请求写坏时，日志里只有错误的种类；内存够用"
}

# directory_gone MACHINE: without the option nothing of it is left but its data.
directory_gone() {
  docker exec "$name-$1" sh -c '
    left=$(docker ps -aq --filter label=com.docker.compose.service=directory
      docker ps -aq --filter label=com.docker.compose.service=directory-db
      docker network ls -q --filter name=usir_directory
      docker volume ls -q --filter name=usir_directory
      ls /opt/usir/config | grep "^directory" | grep -vx directory.caddy)
    [ -z "$left" ] && [ -n "$(ls /opt/usir/data/directory-db)" ]' ||
    fail "$1 上还有目录的容器、网络或者配置，或者它的数据没有留下"
}

# publish MACHINE: what an operator puts on the website: an announcement, in a copy of all
# the texts, and the app's number in the App Store. two_servers.py looks for both.
publish() {
  local log=$work/out/$1-publish.txt
  docker cp -q "$root/web/site/content" "$name-$1:/root/content"
  docker exec "$name-$1" sh -c '
    for language in zh en; do
      printf "\n两台服务器的公告\n" >>"/root/content/$language/announcements.md" || exit
    done
    /opt/usir/bin/publish-site --text /root/content --app-store-id 1234567890 &&
      rm -r /root/content' >"$log" 2>&1 || fail "$1 的官网没有更新"
  grep -q '和这一版自带的不同：en/announcements.md zh/announcements.md$' "$log" ||
    fail "$1 没有只记下和自带的不同的文字"
}

# A version that closes a hole comes out: the self-check tells the operator.
check_newer() {
  local log=$work/out/$1-newer.txt
  echo '{"v": 1, "release": 999999, "security": 999999, "date": "2030-01-01"}' >"$raw/$release_file"
  docker exec "$name-$1" /opt/usir/bin/selfcheck >"$log" 2>&1 || fail "有安全更新时 $1 的自检没有通过"
  grep -q '^注意  有安全更新：第 999999 版' "$log" || fail "$1 的自检没有说有安全更新"
  printf '        通过  %s\n' "发布安全更新以后，自检提示升级"
}

# ---- The run ----------------------------------------------------------------------

trap finish EXIT
clear_away
mkdir "$work/out"
echo '{}' >"$work/state.json"

say "准备：两台全新的机器（${systems[*]}），GitHub 和 Let's Encrypt 的替身"
docker network create --subnet "$subnet" "$name" >/dev/null
for system in $(printf '%s\n' "${systems[@]}" | sort -u); do build_machine "$system"; done
start_internet
start_machine m1 "${systems[0]}" "$hs1 $directory $site" 44.128.7.11
start_machine m2 "${systems[1]}" "$hs2" 44.128.7.12 "${least[@]}"

say "两台各运行一条命令：sudo bash install.sh --domain <域名>，第一台带着社群目录和官网，第二台用它的目录"
run_install m1 --domain "$hs1" --directory-domain "$directory" --site-domain "$site" &
first=$!
run_install m2 --domain "$hs2" --directory-url "https://$directory" &
second=$!
wait "$first" || fail "$hs1 没有装好"
wait "$second" || fail "$hs2 没有装好"
grep -qx '通过  官网的注销页管的是这台服务器的账号' "$work/out/m1.txt" || fail "$hs1 的自检没有看官网"
say "都装好了，自检全部通过"

say "从外面用这两台服务器"
outside first
outside other 44.128.7.22
check_again m1 m2
publish m1
outside published

say "把 $hs2 搬到第三台全新的机器：备份，旧机器不在了，在新机器上从备份恢复"
docker exec "$name-m2" /opt/usir/bin/backup >"$work/out/backup.txt" 2>&1 || fail "$hs2 的备份没有做成"
backup=$(docker exec "$name-m2" sh -c 'ls /opt/usir/backups/usir-backup-*.tar.age')
docker cp -q "$name-m2:$backup" "$work/${backup##*/}"
docker cp -q "$name-m2:/opt/usir/secrets/backup_key" "$work/backup_key"
docker rm -f -v "$name-m2" >/dev/null
outside away
start_machine m3 "${systems[1]}" "$hs2" 44.128.7.13 "${least[@]}"
docker cp -q "$work/${backup##*/}" "$name-m3:/root/"
docker cp -q "$work/backup_key" "$name-m3:/root/"
run_install m3 --restore "${backup##*/}" --backup-key backup_key || fail "$hs2 没有恢复"
outside moved
check_again m1 m3

say "在原来的机器上从备份恢复 $hs1 和它的社群目录、官网；去掉目录，官网换到服务器的域名；再装回目录，去掉官网"
docker exec "$name-m1" sh -c '
  /opt/usir/bin/backup && cd /opt/usir && docker compose down && mv /opt/usir /root/before &&
  mv /root/before/backups/usir-backup-*.tar.age /root/' >"$work/out/backup.txt" 2>&1 ||
  fail "$hs1 的备份没有做成"
backup=$(docker exec "$name-m1" sh -c 'ls /root/usir-backup-*.tar.age')
run_install m1 --restore "$backup" --backup-key /root/before/secrets/backup_key || fail "$hs1 没有恢复"
outside listed
outside published
run_install m1 --directory-domain "" --site-domain "$hs1" ||
  fail "$hs1 的社群目录没有去掉，或者官网没有换到它的域名"
directory_gone m1
outside unlisted
outside here
run_install m1 --directory-domain "$directory" --site-domain "" ||
  fail "$hs1 的社群目录没有装回来，或者官网没有去掉"
outside listed
outside siteless
check_again m1
check_newer m1
say "全部通过"
