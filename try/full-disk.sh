#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# full-disk.sh HOME DISK: the disk of an installed server runs full and gets space again.
# What the server does by itself is measured; nothing of it is started by hand, unless it
# stays away. As root, in the server's network.
set -uo pipefail
home=$1 disk=$2
root=$(cd "$(dirname "$0")/.." && pwd)
work=$(mktemp -d /dev/shm/full.XXXXXX)
domain=usir-install.test
began=$(date +%s)
compose() { docker compose --project-directory "$home" -f "$home/compose.yaml" "$@"; }
say() { printf '%5d  %s\n' "$(($(date +%s) - began))" "$*"; }
states() { timeout 20 docker ps -a --format '{{.Names}} {{.Status}}' 2>&1 | sed 's/usir-install-//; s/-1 / /' | sort | tr '\n' ';' | cut -c1-420; echo; }
clients() {
  compose exec -T -u 991:991 synapse python -I -c "$(cat "$root/tests/e2e/wp1/restore_clients.py")" "$@" \
    <"$work/clients.json" >"$work/clients.new" && mv "$work/clients.new" "$work/clients.json"
}
left() { df -B1 --output=avail "$disk" | tail -1 | tr -d ' '; }
# fill WHO: until WHO gets no more space. A file system keeps 5 % for root.
fill() {
  local file=$disk/filler-$1 size
  : >"$file" && chown "$1" "$file"
  for size in 67108864 1048576 65536 4096; do
    while setpriv --reuid "$1" --clear-groups fallocate -o "$(stat -c %s "$file")" -l $size "$file" 2>/dev/null; do :; done
  done
  say "满了：$1 再也写不进去，df 说还有 $(left) 字节"
}
space() { rm -f "$disk"/filler-*; say "又有地方了：$(left) 字节"; }
# The log of the database grows, as on a server in use.
press() {
  for _ in $(seq "$1"); do
    timeout 20 docker exec -i "$(docker ps -q --filter name=db-1 | head -1)" psql -U synapse -d synapse -qAtc \
      "CREATE TABLE IF NOT EXISTS try_full (x text); INSERT INTO try_full SELECT repeat(md5(g::text), 30) FROM generate_series(1, 2000) g; SELECT pg_switch_wal()" </dev/null 2>&1 | grep -v "^[0-9A-F]*/" | cut -c1-160 | head -2
  done
}
comes_back() {
  local since=$(date +%s) patience=$1
  while :; do
    if [ "$(tail -n 1 "$work/state" 2>/dev/null)" = ok ] && [ "$(stat -c %Y "$work/state")" -ge $((since + 3)) ]; then
      say "自己恢复了：腾出地方 $(($(date +%s) - since)) 秒以内又能发消息"
      return 0
    fi
    [ $(($(date +%s) - since)) -lt "$patience" ] || break
    sleep 1
  done
  say "过了 $patience 秒还没有恢复"
  return 1
}
grep -q " $domain\$" /etc/hosts || echo "127.0.0.1 $domain" >>/etc/hosts
echo '{}' >"$work/clients.json"
"$home/bin/usir-admin" config set common.messages_per_minute=0 >/dev/null
clients register "$("$home/bin/usir-admin" invite create --count 1 --max-uses 2 --days 1 --name full)" || exit 1
ca=$home/data/caddy/caddy/pki/authorities/local/root.crt
cp "$ca" "$work/ca.crt"
python3 "$root/try/writer.py" "$work" "$domain" >"$work/writer.log" 2>&1 &
writer=$!
say "$(states)"; sleep 10; cat "$work/writer.log"
bad=0
trial() { # name, who fills, seconds, how often the log is switched
  say "== $1"
  fill "$2"
  press "$4"
  for _ in $(seq $(($3 / 15))); do sleep 15; say "$(states)"; done
  space
  if ! comes_back 420; then
    bad=1
    say "$(states)"
    docker ps -aq | xargs docker inspect --format '{{.Name}} {{.State.Status}} code={{.State.ExitCode}} restarts={{.RestartCount}} error={{.State.Error}}' | cut -c1-300
    say "现在像管理员那样：docker compose up -d"
    compose up -d 2>&1 | tail -5
    comes_back 300 || bad=2
  fi
  say "$(states)"
}
trial "普通用户写满，一分钟，没有别的事" 991 60 0
trial "普通用户写满，两分钟，数据库的日志在长" 991 120 12
trial "连 root 的那 5% 也没有了，一分钟" root 60 0
trial "连 root 的那 5% 也没有了，三分钟，数据库的日志在长" root 180 12
say "== 再来一次，这回满的时候数据库正好重启"
fill root
timeout 60 docker restart "$(docker ps -aq --filter name=db-1 | head -1)" 2>&1 | cut -c1-300
for _ in 1 2 3 4; do sleep 15; say "$(states)"; done
space
if ! comes_back 420; then
  bad=1; say "$(states)"
  docker ps -aq | xargs docker inspect --format '{{.Name}} {{.State.Status}} code={{.State.ExitCode}} restarts={{.RestartCount}} error={{.State.Error}}' | cut -c1-300
  compose up -d 2>&1 | tail -5
  comes_back 300 || bad=2
fi
touch "$work/stop"; wait $writer; echo "写消息的人说："; cat "$work/writer.log"
"$home/bin/selfcheck" 2>&1 | grep -v "^通过" | head -20
echo "---- 数据库的日志"; compose logs --no-color db 2>&1 | grep -a "FATAL\|PANIC\|LOG:  database system\|No space" | cut -c1-200 | uniq -c -f 6 | tail -60
echo "---- Synapse"; compose logs --no-color synapse 2>&1 | grep -a " ERROR \| CRITICAL " | sed 's/.*ERROR/ERROR/' | cut -c1-140 | sort | uniq -c | sort -rn | head -30
echo "结果：$bad"; exit $bad
