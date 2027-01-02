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
umask 077
# Whatever language the machine is set to (install.sh says why).
export LC_ALL=C.UTF-8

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
directory_domain=$(setting USIR_DIRECTORY_DOMAIN)
site_domain=$(setting USIR_SITE_DOMAIN)
admin_from=$(setting USIR_ADMIN_FROM)
backup_daily=$(setting USIR_BACKUP_DAILY)
backup_timer="" backup_result=""
if [ -n "$backup_daily" ]; then
  # Whether systemd starts one, and how the last one ended.
  backup_timer=$(systemctl is-active usir-backup.timer 2>/dev/null) || true
  backup_result=$(systemctl show -p Result --value usir-backup.service 2>/dev/null) || true
fi
# Whether the cloud storage for the backups takes one, and what bin/backup says about it.
copy_to=$(setting USIR_BACKUP_COPY_URL)
copy_works="" copy_says=""
if [ -n "$copy_to" ]; then
  copy_to=${copy_to#https://} copy_to=${copy_to%%/*}
  if copy_says=$(timeout 120 "$here/backup" --copy-check 2>&1 </dev/null); then copy_works=yes; fi
fi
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

# Why the community directory on this server finds no listings of it, in the directory's own
# words; nothing when it finds them. Asked once the certificates are there.
directory_problem=""
ask_directory() {
  [ -n "$directory_domain" ] || return 0
  if directory_problem=$("${compose[@]}" exec -T directory \
    /usr/local/bin/usir-directory --probe "$domain" 2>&1 </dev/null); then
    directory_problem=""
  else
    directory_problem=${directory_problem:-no answer}
  fi
}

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
    -e USIR_CHECK_DIRECTORY_DOMAIN="$directory_domain" \
    -e USIR_CHECK_DIRECTORY_PROBLEM="$directory_problem" \
    -e USIR_CHECK_SITE_DOMAIN="$site_domain" \
    -e USIR_CHECK_ADMIN_FROM="$admin_from" \
    -e USIR_CHECK_BACKUP_DAILY="$backup_daily" \
    -e USIR_CHECK_BACKUP_TIMER="$backup_timer" \
    -e USIR_CHECK_BACKUP_RESULT="$backup_result" \
    -e USIR_CHECK_COPY_TO="$copy_to" \
    -e USIR_CHECK_COPY_WORKS="$copy_works" \
    -e USIR_CHECK_COPY_SAYS="$copy_says" \
    -e USIR_CHECK_REFUSALS="$refusals" \
    -e USIR_CHECK_LOGS=stdin \
    synapse python -I -c "$(cat "$here/selfcheck.py")" "$@"
}

# The checks run inside the Synapse container (check execs into it). When that container is not
# running, most often because the disk filled and Docker could not bring it back up, there is
# nothing to check; tell the operator the one command that starts everything again, instead of
# letting `docker compose exec` abort with its own terse "service synapse is not running".
need_containers_running() {
  local running
  running=$("${compose[@]}" ps --services --filter status=running 2>/dev/null) || true
  printf '%s\n' "$running" | grep -qxF synapse && return 0
  echo "服务器的容器没有在运行，自检跑不了。" >&2
  echo "磁盘满过以后 Docker 有时自己开不起来。在 $home 里把它们都启动起来：" >&2
  echo >&2
  echo "    cd $home && sudo docker compose up -d" >&2
  exit 2
}

# First requests with made-up client addresses in every forwarding header, then
# the checks, with the logs of every container (those requests' included) on
# standard input: none of the addresses may turn up in them or in the database.
need_containers_running
check plant </dev/null
ask_directory
"${compose[@]}" logs --no-color 2>&1 | check
