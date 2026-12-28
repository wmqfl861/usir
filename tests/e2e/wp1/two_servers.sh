#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Acceptance of the one-click install: two fresh Ubuntu machines, each installed
# with the one command of server/deploy/README.md, federate with each other, and
# from outside only what should be open can be reached. The first is the official
# server, with the community directory (docs/adr/0024-official-directory.md), which
# the second uses without being told of it, and the website
# (docs/adr/0025-official-website.md), whose operator then puts something on it. The
# second has a mail server, so that people sign up there with an address, and stores its
# backups in the cloud too. The machine of the first restarts, and all of it is back without
# anyone's doing. Then the second server moves to a third fresh machine from the backup in
# the cloud, where one is made every day as before, also while the cloud takes none, and
# the first comes back from one on its own machine, goes on without its
# directory and with the website under its own name, and at last with the directory again,
# without a website and with its back end for one address only
# (docs/adr/0007-admin-console.md). All of this is installed from a release with the
# project's signature (docs/adr/0022-signed-server-releases.md), and when the next one is
# out, the first server upgrades to it.
#
#   tests/e2e/wp1/two_servers.sh [--systems "ubuntu:24.04 ubuntu:24.04"] [--keep]
#
# A machine is a container with systemd as its first process and only what a new
# server has: no Docker, no age, no source. The command is the documented one:
# curl fetches install.sh, which fetches the newest release and checks its signature,
# installs Docker from Docker's apt repository, pulls and builds the images, has a
# certificate issued and checks itself. It and the operator's other commands run in a
# terminal, as when someone types them (typed below). Five things around the machines are
# stand-ins, the first two in one container ("internet"), which the test's network finds
# under their names:
#
# - GitHub hands out this checkout, uncommitted changes of tracked files included, as the
#   branch main and as two releases, one after the other. Nobody here has the project's
#   keys, so these are signed with keys made for this run, and the install.sh on main has
#   their public halves (tools/release/trial_release.py): its check of the signature is
#   the real one;
# - acme-v02.api.letsencrypt.org is the ACME server in Caddy, whose certificates come
#   from a root made for this run. Like Let's Encrypt it connects to the domain's
#   ports 80 and 443 before it issues one. So is acme-staging-v02, where Caddy tries
#   again when it did not get one. The machines trust this root: it is in
#   their CA bundle, and their container runtime puts that bundle into every
#   container (trust_the_test_root below). No file of the product is changed;
# - mail.usir.test is Mailpit, set up like a mail server that one rents: it wants STARTTLS,
#   for which it has a certificate of that root, a user and a password;
# - storage.usir.test is cloud storage, with one bucket for a key that this run makes
#   (server/synapse-modules/tests/deploy/cloud_storage.py, with "internet" in front of it);
# - the addresses are public ones, as Synapse and coturn refuse to connect to private
#   and documentation addresses: 44.128.0.0/16 belongs to the network of the radio
#   amateurs, which keeps it for tests and never routes it.
#
# What a phone or another computer would do comes from two_servers.py, in a container
# of its own on that network. Both machines pull their images through mirror.gcr.io.
#
# --systems: the images of the first and the second machine; the third is like the
# second. install.sh supports debian:12, debian:13, ubuntu:22.04, ubuntu:24.04 and
# ubuntu:26.04, whose systemd wants a host with cgroup v2.
# --keep: leave everything running at the end, for a look at it; the next run clears it.
#
# Needs Docker with privileged containers, Python with tools/requirements.txt, about 20 GB
# of disk and 15 minutes, of which compiling the directory takes the first machine a few.
# Behind a proxy that re-terminates TLS, USIR_BUILD_CA names its CA bundle, as for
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
# In the releases that are made here the project's server is called usir.test. So the
# directory of the first machine is the one that a server finds which was told nothing.
official=usir.test directory=directory.usir.test
hs1=hs1.usir.test hs2=hs2.usir.test site=www.usir.test
mail=mail.usir.test storage=storage.usir.test
# What README.md of server/deploy gives as the least, for the second and the third
# machine: one core and 2 GB of memory. No swap.
least=(--cpus 1 --memory 2g --memory-swap 2g)
synapse_image=$(sed -n 's/^FROM \([^ ]*\).*/\1/p' "$root/server/deploy/synapse/Dockerfile")
caddy_image=$(sed -n 's/^ *image: \(caddy:[^ ]*\)$/\1/p' "$root/server/deploy/compose.yaml")
mail_image=$(sed -n 's/^ *image: \(axllent[^ ]*\)$/\1/p' "$root/server/deploy/dev/compose.yaml")
work=$(mktemp -d /tmp/usir-two-servers.XXXXXX)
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

# number DIR: which release it is.
number() { sed -n 's/.*"release":\([0-9]*\)[,}].*/\1/p' "$1/signed-release.json"; }

# Two releases, the one that the machines install and the next one, which closes a hole,
# in releases/first and releases/next. And main itself, which install.sh takes with --ref.
make_releases() {
  local sha source=$work/source site=$work/internet
  # A commit of this checkout with its uncommitted changes, on no branch.
  sha=$(git -C "$root" -c user.name=usir -c user.email=usir@usir.test stash create)
  sha=${sha:-$(git -C "$root" rev-parse HEAD)}
  git clone -q --shared --no-checkout "$root" "$source"
  git -C "$source" checkout -q --detach "$sha"
  local -a trial=(python3 "$source/tools/release/trial_release.py" --keys "$work/keys.json"
    --constant "official_server_name=$official")
  "${trial[@]}" "$work/releases/first" >/dev/null
  "${trial[@]}" "$work/releases/next" --release "$(($(number "$work/releases/first") + 1))" --security >/dev/null
  mkdir -p "$site"/{api/repos/wmqfl861/usir/commits,codeload/wmqfl861/usir/tar.gz}
  echo "$sha" >"$site/api/repos/wmqfl861/usir/commits/main"
  git -C "$root" archive --format=tar.gz --prefix="usir-$sha/" -o "$site/codeload/wmqfl861/usir/tar.gz/$sha" "$sha"
}

# release DIR: the project has signed it. So main has its manifest, which every server asks
# for once a day, and its install.sh, and GitHub its package.
release() {
  local main=$work/internet/raw/wmqfl861/usir/main/server/deploy page
  page=$work/internet/assets/wmqfl861/usir/releases/download/server-v$(number "$1")
  mkdir -p "$main" "$page"
  cp "$1/install.sh" "$1/signed-release.json" "$main/"
  cp "$1"/usir-server-*.tar.gz "$page/"
  chmod -R a+rX "$work/internet"
}

start_internet() {
  local site=$work/internet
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
# The real one sends whoever wants a package there too.
github.com {
	tls internal
	redir https://release-assets.githubusercontent.com{uri}
}
release-assets.githubusercontent.com {
	tls internal
	root /srv/assets
	file_server
}
# Nobody asks for this page: start_mail takes its certificate.
mail.usir.test {
	tls internal
}
# start_storage
storage.usir.test {
	tls internal
	reverse_proxy 44.128.7.4:9000
}
EOF
  chmod -R a+rX "$site"
  docker run -d --name "$name-internet" --label "$name=internet" \
    --network "$name" --ip 44.128.7.2 \
    --network-alias raw.githubusercontent.com --network-alias api.github.com \
    --network-alias codeload.github.com --network-alias github.com \
    --network-alias release-assets.githubusercontent.com \
    --network-alias acme-v02.api.letsencrypt.org \
    --network-alias acme-staging-v02.api.letsencrypt.org --network-alias "$storage" \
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

# The mail server; the password of its user is for the operator of the second machine.
start_mail() {
  local file certificate=/data/caddy/certificates/local/$mail/$mail
  mkdir "$work/mail"
  for file in crt key; do
    for _ in $(seq 60); do
      if docker cp -q "$name-internet:$certificate.$file" "$work/mail/$file" 2>/dev/null; then break; fi
      sleep 0.5
    done
    [ -s "$work/mail/$file" ] || fail "发邮件的替身没有拿到证书"
  done
  openssl rand -hex 16 >"$work/mail/password"
  echo "usir:$(cat "$work/mail/password")" >"$work/mail/users"
  docker run -d --name "$name-mail" --label "$name=mail" --user 0:0 \
    --network "$name" --ip 44.128.7.3 --network-alias "$mail" -v "$work/mail:/mail:ro" \
    -e MP_SMTP_BIND_ADDR=0.0.0.0:587 -e MP_SMTP_REQUIRE_STARTTLS=true \
    -e MP_SMTP_TLS_CERT=/mail/crt -e MP_SMTP_TLS_KEY=/mail/key -e MP_SMTP_AUTH_FILE=/mail/users \
    -e MP_SMTP_DISABLE_RDNS=true -e MP_DISABLE_VERSION_CHECK=true "$mail_image" >/dev/null
}

# start_storage KEY: the bucket "backups" for this key, with what is in it already, in
# storage/. Started again with another key it is what an operator meets whose key has expired.
start_storage() {
  docker rm -f "$name-storage" >/dev/null 2>&1 || true
  docker run -d --name "$name-storage" --label "$name=storage" --user 0:0 \
    --network "$name" --ip 44.128.7.4 -e PYTHONDONTWRITEBYTECODE=1 \
    -v "$root/server:/server:ro" -v "$work/storage:/objects" --entrypoint python \
    "$synapse_image" /server/synapse-modules/tests/deploy/cloud_storage.py \
    9000 backups usir "$1" /objects >/dev/null
}

# in_the_cloud NUMBER: so many backups are there, and nothing else.
in_the_cloud() {
  local -a there
  mapfile -t there < <(ls "$work/storage")
  [ "${#there[@]}" = "$1" ] || fail "云存储里应当有 $1 个备份：${there[*]}"
  for file in "${there[@]}"; do
    [[ $file == "usir-backup-$hs2-"*.tar.age ]] || fail "云存储里有不是备份的东西：$file"
  done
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

# The CA bundle of the proxy that the machines are behind, if there is one.
machine_ca=${USIR_BUILD_CA:+/usr/local/share/ca-certificates/proxy.crt}

# typed MACHINE LOG COMMAND...: what an operator types there, in a terminal. Some programs do
# something else in one, and whatever reads from it in the background is stopped for good,
# which nobody sees without a terminal. No one answers here, so what waits for someone never
# ends: it has ten minutes, twice what the slowest takes. The log holds what one could read
# at the end.
typed() {
  local machine=$1 log=$work/out/$2.txt status=0
  shift 2
  timeout 600 docker exec -t -w /root -e CA="$machine_ca" "$name-$machine" \
    sh -c 'stty rows 40 cols 120 && exec "$@"' sh "$@" \
    </dev/null >"$work/screen-$machine" 2>&1 || status=$?
  # Without colours, moves of the cursor and what was written over.
  sed -E 's/\x1b\[[0-9;?]*[A-Za-z]//g; s/\r+$//; s/.*\r//' "$work/screen-$machine" >"$log"
  if [ "$status" = 124 ]; then
    echo "$machine 上的命令等了 10 分钟还没有做完。被终端停住的进程："
    docker exec "$name-$machine" sh -c '
      for file in $(grep -l "^State:.*(stopped)" /proc/[0-9]*/status 2>/dev/null); do
        tr "\0" " " <"${file%status}cmdline" && echo
      done'
  fi >&2
  return "$status"
}

# run_install MACHINE OPTIONS...: the documented command.
run_install() {
  local machine=$1
  shift
  typed "$machine" "$machine" sh -c '
    curl -fsSLO https://raw.githubusercontent.com/wmqfl861/usir/main/server/deploy/install.sh &&
      sudo USIR_BUILD_CA="$CA" bash install.sh "$@"' sh "$@"
}

# ---- Outside ----------------------------------------------------------------------

# outside STEP [ADDRESS]: a step of two_servers.py. What the steps pass on, access
# tokens included, stays in $work.
outside() {
  docker run --rm -i --label "$name=outside" --network "$name" --ip "${2:-44.128.7.21}" \
    -e PYTHONDONTWRITEBYTECODE=1 -v "$here:/e2e:ro" -v "$work/root.crt:/root.crt:ro" \
    -v "$work/out:/out:ro" --entrypoint python "$synapse_image" \
    /e2e/two_servers.py "$1" --ca /root.crt "$hs1" "$hs2" "$directory" "$site" "$mail" \
    <"$work/state.json" >"$work/state.new" || fail "从外面做的这一步没有通过：$1（见上面）"
  mv "$work/state.new" "$work/state.json"
}

# daily_backup MACHINE: the one that systemd is to make every day at 03:30, made now.
daily_backup() {
  docker exec "$name-$1" sh -ec '
    systemctl show -p NextElapseUSecRealtime usir-backup.timer | grep -q " 03:30:00 "
    systemctl start usir-backup.service
    made=$(sha256sum /opt/usir/backups/usir-backup-*.tar.age | cut -d" " -f1)
    grep -qxF "  SHA-256 $made" /var/log/usir-backup.log' ||
    fail "$1 每天的自动备份没有做成，或者没有记进 /var/log/usir-backup.log"
}

# check_again MACHINE...: the self-check once more, now that people have used the servers,
# what the database logs of an error, and whether the memory was enough.
check_again() {
  local machine killed log
  for machine in "$@"; do
    typed "$machine" "$machine-again" sudo /opt/usir/bin/selfcheck || fail "用过以后 $machine 的自检没有通过"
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

# has_release MACHINE DIR: this release is what it was installed from.
has_release() {
  docker exec "$name-$1" cat /opt/usir/signed-release.json 2>&1 | cmp -s - "$2/signed-release.json" ||
    fail "$1 没有留下第 $(number "$2") 版签好的清单"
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
  typed "$1" "$1-publish" sh -c '
    for language in zh en; do
      printf "\n两台服务器的公告\n" >>"/root/content/$language/announcements.md" || exit
    done
    /opt/usir/bin/publish-site --text /root/content --app-store-id 1234567890 &&
      rm -r /root/content' || fail "$1 的官网没有更新"
  grep -q '和这一版自带的不同：en/announcements.md zh/announcements.md$' "$log" ||
    fail "$1 没有只记下和自带的不同的文字"
}

# restart MACHINE: as the provider does for maintenance. No one is there to start anything.
restart() {
  docker restart "$name-$1" >/dev/null
  for _ in $(seq 120); do
    if docker exec "$name-$1" sh -c '
      curl -sf -o /dev/null http://127.0.0.1:8008/health &&
        [ -z "$(docker ps -q --filter health=starting --filter health=unhealthy)" ]'; then return 0; fi
    sleep 1
  done
  fail "$1 重启以后，服务器两分钟里没有自己回来"
}

# upgrade MACHINE: the next release closes a hole. The self-check tells the operator, and
# the command that install.sh has left on the server installs it.
upgrade() {
  local next log=$work/out/$1-newer.txt
  next=$(number "$work/releases/next")
  release "$work/releases/next"
  typed "$1" "$1-newer" sudo /opt/usir/bin/selfcheck || fail "有安全更新时 $1 的自检没有通过"
  grep -q "^注意  有安全更新：第 $next 版" "$log" || fail "$1 的自检没有说有安全更新"
  log=$work/out/$1-upgrade.txt
  typed "$1" "$1-upgrade" sh -c 'sudo USIR_BUILD_CA="$CA" usir-admin upgrade' || fail "$1 没有升级"
  grep -q "^通过  版本：第 $next 版（.*），是最新的$" "$log" || fail "$1 升级以后跑的不是新的一版"
  has_release "$1" "$work/releases/next"
}

# ---- The run ----------------------------------------------------------------------

trap finish EXIT
clear_away
mkdir "$work/out"
echo '{}' >"$work/state.json"

say "准备：两台全新的机器（${systems[*]}），GitHub 和 Let's Encrypt 的替身，签好的两版"
docker network create --subnet "$subnet" "$name" >/dev/null
for system in $(printf '%s\n' "${systems[@]}" | sort -u); do build_machine "$system"; done
make_releases
release "$work/releases/first"
start_internet
start_mail
mkdir "$work/storage"
openssl rand -hex 16 >"$work/storage-key"
start_storage "$(cat "$work/storage-key")"
start_machine m1 "${systems[0]}" "$hs1 $directory $site" 44.128.7.11
start_machine m2 "${systems[1]}" "$hs2" 44.128.7.12 "${least[@]}"

say "两台各运行一条命令：sudo bash install.sh --domain <域名>，第一台带着社群目录和官网，第二台没有说用哪个目录，自己找到它，有发邮件的服务器，备份再存一份到云存储"
docker exec -i "$name-m2" sh -c 'umask 077 && cat >/root/smtp-password' <"$work/mail/password"
docker exec -i "$name-m2" sh -c 'umask 077 && cat >/root/storage-key' <"$work/storage-key"
run_install m1 --domain "$hs1" --directory-domain "$directory" --site-domain "$site" &
first=$!
run_install m2 --domain "$hs2" --smtp-host "$mail" --smtp-user usir \
  --smtp-password-file smtp-password --mail-from "usir@$hs2" --operator-email operator@example.test \
  --backup-daily 03:30 --backup-copy-url "https://$storage/backups" --backup-copy-key-id usir \
  --backup-copy-secret-file storage-key &
second=$!
wait "$first" || fail "$hs1 没有装好"
wait "$second" || fail "$hs2 没有装好"
grep -qx '通过  官网的注销页管的是这台服务器的账号' "$work/out/m1.txt" || fail "$hs1 的自检没有看官网"
grep -qx '    别的服务器不用设置就连它' "$work/out/m1.txt" || fail "$hs1 没有说它装的是官方的目录"
grep -qx '    给 operator@example.test 寄了一封，邮件服务器收下了。' "$work/out/m2.txt" ||
  fail "$hs2 没有说给运营者试试的信寄出去了"
grep -qx "通过  备份再存一份到 $storage：还没有，下一次备份时存过去" "$work/out/m2.txt" ||
  fail "$hs2 的自检没有试云存储"
in_the_cloud 0
for machine in m1 m2; do has_release "$machine" "$work/releases/first"; done
# What people with a server of their own compare install.sh with before they run it.
docker exec "$name-m1" grep -rq "$(sha256sum "$work/releases/first/install.sh" | cut -d' ' -f1)" \
  /opt/usir/data/site/www || fail "$hs1 的官网上没有这一版 install.sh 的 SHA-256"
say "都装好了，自检全部通过"

say "从外面用这两台服务器"
outside first
outside other 44.128.7.22
check_again m1 m2
publish m1
outside published

say "$hs1 的机器重启"
restart m1
check_again m1
outside published

say "把 $hs2 搬到第三台全新的机器：备份，旧机器不在了，在新机器上从云存储里的那一份恢复"
typed m2 backup sudo /opt/usir/bin/backup || fail "$hs2 的备份没有做成，或者没有存到云存储"
in_the_cloud 1
backup=$(ls "$work/storage")
grep -qxF "  SHA-256 $(sha256sum "$work/storage/$backup" | cut -d' ' -f1)" "$work/out/backup.txt" ||
  fail "云存储里的不是 $hs2 刚做的那个备份"
docker cp -q "$name-m2:/opt/usir/secrets/backup_key" "$work/backup_key"
docker rm -f -v "$name-m2" >/dev/null
outside away
start_machine m3 "${systems[1]}" "$hs2" 44.128.7.13 "${least[@]}"
docker cp -q "$work/storage/$backup" "$name-m3:/root/"
docker cp -q "$work/backup_key" "$name-m3:/root/"
run_install m3 --restore "$backup" --backup-key backup_key || fail "$hs2 没有恢复"
outside moved

say "云存储换了密钥，存不进去：每天的自动备份照做，自检说出原因；换回来以后，一起存过去"
start_storage another
daily_backup m3
in_the_cloud 1
check_again m1 m3
grep -qx '通过  每天 03:30 自动备份' "$work/out/m3-again.txt" || fail "$hs2 的自检没有说它每天自动备份"
grep -qx "注意  备份现在存不到 $storage 去" "$work/out/m3-again.txt" ||
  fail "$hs2 的自检没有说备份存不到云存储"
start_storage "$(cat "$work/storage-key")"
typed m3 backup-again sudo /opt/usir/bin/backup || fail "$hs2 的备份没有存到云存储"
in_the_cloud 3

say "在原来的机器上从备份恢复 $hs1 和它的社群目录、官网；去掉目录，官网换到服务器的域名，这一次装没有签名的 main；再从签好的那一版装，装回目录，去掉官网，后台只让一个地址打开"
typed m1 backup sh -c '
  /opt/usir/bin/backup && cd /opt/usir && docker compose down && mv /opt/usir /root/before &&
  mv /root/before/backups/usir-backup-*.tar.age /root/' || fail "$hs1 的备份没有做成"
backup=$(docker exec "$name-m1" sh -c 'ls /root/usir-backup-*.tar.age')
run_install m1 --restore "$backup" --backup-key /root/before/secrets/backup_key || fail "$hs1 没有恢复"
outside listed
outside published
run_install m1 --ref main --directory-domain "" --site-domain "$hs1" ||
  fail "$hs1 的社群目录没有去掉，或者官网没有换到它的域名"
docker exec "$name-m1" test ! -e /opt/usir/signed-release.json || fail "装了没有签名的一版，签好的清单还在"
directory_gone m1
outside unlisted
outside here
run_install m1 --directory-domain "$directory" --site-domain "" --admin-from 44.128.7.22 ||
  fail "$hs1 的社群目录没有装回来，或者官网没有去掉"
outside listed 44.128.7.22
outside elsewhere
outside siteless
has_release m1 "$work/releases/first"
check_again m1
grep -q '^通过  后台只让写明的 1 个地址或者网段打开' "$work/out/m1-again.txt" ||
  fail "$hs1 的自检没有从别的地址试后台"

say "修好一个漏洞的下一版发布了：$hs1 的自检提示，用留在服务器上的命令升级"
upgrade m1
outside listed 44.128.7.22
outside elsewhere
say "全部通过"
