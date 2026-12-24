#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Backup, restore and upgrade of a server installed by server/deploy/install.sh,
# the way an operator does them, on the machine of that install, as root:
#
#   sudo bash tests/e2e/wp1/backup_restore.sh /tmp/usir-install
#
# 1. Marks in the database (an invite code, a tunable, and what an operator can
#    still take back for some days), two accounts with a device each
#    (restore_clients.py) and the hashes of the server's keys, taken while it runs.
# 2. Two backups with bin/backup, the second with --keep 1: one file is left,
#    readable by root only, with no plain text in it and without the backup key;
#    --verify passes with the server's key, naming the SHA-256 that the backup
#    printed, and fails with another key. The two accounts write on after it.
# 3. The server stopped and moved aside. install.sh --restore refuses another
#    key, and another server name (after unpacking: a half-done restore is
#    left), then restores into the same --home, clearing the half-done one
#    first. install.sh ends with its self-check, so exit status 0 means every
#    check passed. The marks and the keys must be back, the backup key with
#    them, and no first invite codes handed out again. A device that comes back
#    with its sync token from after the backup gets what the other one sent since
#    the restore, and none of its one-time keys is handed out again. The days in
#    which something can be taken back count anew. Another --restore into the home
#    now in use is refused.
# 4. install.sh again as a new version (a made-up revision): it must back up
#    into backups/before-upgrade first, a backup of the version before, delete
#    the one there from long ago, and install as before.
# 5. what the operator does when a backup and its key are in other hands:
#    bin/logout-all gives the service account another token, install.sh
#    --new-secrets replaces the keys, the signing key and the certificates and
#    passes its self-check. A back office link, a session in the back office and
#    the devices' tokens from before are refused, the two accounts log in again
#    and write on, and the old backup key opens the old backups only.
#
# The moved-aside install and the backups are deleted at the end; the restored
# server is left running (CI's clean-up step takes it down). It prints no
# secret and no invite code. Exit status 0 when all of it held. It moves the
# install aside, changes a tunable and installs a made-up version, so it runs
# only against a test server: --tls internal, or a server name in .test.

set -euo pipefail

home=${1:?usage: backup_restore.sh <install home, e.g. /tmp/usir-install>}
home=${home%/}
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
install=$root/server/deploy/install.sh
moved=$home.before-restore
work=$(mktemp -d /tmp/usir-backups.XXXXXX)
trap 'rm -rf "$work"' EXIT

pass() { printf '通过  %s\n' "$*"; }
fail() {
  printf '没通过 %s\n' "$*" >&2
  exit 1
}

compose() {
  local dir=$1
  shift
  docker compose --project-directory "$dir" -f "$dir/compose.yaml" "$@"
}

# The hashes of the keys a restored server must have again, never the keys.
key_hashes() {
  (cd "$1" && sha256sum secrets/synapse/identity_key secrets/synapse/evidence_key \
    secrets/synapse/turn_secret secrets/postgres_password data/synapse/*.signing.key |
    awk '{print $1}')
}

setting() {
  sed -n "s/^$1='\\(.*\\)'\$/\\1/p" "$home/.env" | tail -n 1
}

# One statement in the server's database; prints what it returns.
sql() {
  compose "$home" exec -T db psql -U synapse -d synapse -v ON_ERROR_STOP=1 -qAtc "$1"
}

# clients STEP [CODE]: a step of restore_clients.py, in the Synapse container,
# whose Python has all it needs. What the steps pass on, access tokens included,
# stays in $work.
clients() {
  compose "$home" exec -T -u 991:991 synapse \
    python -I -c "$(cat "$root/tests/e2e/wp1/restore_clients.py")" "$@" \
    <"$work/clients.json" >"$work/clients.new" || fail "两台设备的这一步没有通过：$1（见上面）"
  mv "$work/clients.new" "$work/clients.json"
}

# install.sh --restore of the backup into $home with these options; its output
# goes to the file named first, and the exit status is the script's.
restore() {
  local log=$1 status=0
  shift
  bash "$install" --restore "$file" --home "$home" "$@" >"$log" 2>&1 || status=$?
  return "$status"
}

[ "$(id -u)" = 0 ] || fail "要用 root 运行"
[ -x "$home/bin/backup" ] || fail "$home 里没有装好的服务器（或者是没有 bin/backup 的旧版本）"
[ "$(setting USIR_TLS)" = internal ] || [[ $(setting USIR_DOMAIN) == *.test ]] ||
  fail "$home 不像是测试用的服务器（--tls internal，或者服务器名在 .test 下）：这个脚本会移走安装、改可调数值，不能对着真的服务器跑"
[ ! -e "$moved" ] || fail "$moved 已经有了"

# ---- 1. marks ---------------------------------------------------------------------
code=$("$home/bin/usir-admin" invite create --count 1 --max-uses 1 --days 1 --name restore-drill)
[ -n "$code" ] || fail "邀请码没有发出来"
"$home/bin/usir-admin" config set relay.daily_mib=1234 >/dev/null
keys=$(key_hashes "$home")
echo '{}' >"$work/clients.json"
clients register "$("$home/bin/usir-admin" invite create --count 1 --max-uses 2 --days 1 --name restore-drill)"
pass "备份前留下记号：一个邀请码，relay.daily_mib = 1234，两个账号各有一台设备和一段私聊"
# A shorter retention, and a community with ten minutes left until it is dissolved. Any
# room does for that: only its times are looked at.
"$home/bin/usir-admin" config set community.retention_max_days=300 >/dev/null
sql "INSERT INTO usir_governance_closures (space_id, state, closed_ts, dissolves_ts)
  SELECT room_id, 'closing', due - 7 * 86400000, due
  FROM rooms, (SELECT (extract(epoch FROM now()) * 1000)::bigint + 600000 AS due) AS ten_minutes
  LIMIT 1"
# And that the operator was told of a full disk, on this machine.
sql "INSERT INTO usir_governance_meta (name, value)
  VALUES ('condition', '{\"since_ts\": 1, \"told\": {\"disk_full\": 2}}')
  ON CONFLICT (name) DO UPDATE SET value = excluded.value"

# ---- 2. backups ---------------------------------------------------------------------
started=$(date +%s)
"$home/bin/backup" --to "$work/backups" >/dev/null
[ "$(sql "SELECT (value::json ->> 'made_ts')::bigint >= ${started}000
  FROM usir_governance_meta WHERE name = 'backup'")" = t ] ||
  fail "服务器不知道刚做好的备份：过几天会说没有备份"
sleep 1
"$home/bin/backup" --to "$work/backups" --keep 1 >"$work/backup.log"
backups=("$work"/backups/usir-backup-*.tar.age)
[ "${#backups[@]}" = 1 ] || fail "--keep 1 之后应该只剩 1 个备份，有 ${#backups[@]} 个"
file=${backups[0]}
[ "$(stat -c '%a %u' "$file")" = "600 0" ] || fail "备份文件不是只有 root 能读：$(stat -c '%a %u' "$file")"
sha=$(sha256sum "$file" | cut -d' ' -f1)
grep -qx "  SHA-256 $sha" "$work/backup.log" || fail "备份时打印的 SHA-256 不是这个文件的"
pass "备份写好了，--keep 1 删掉了较早的一个，只有 root 能读（$(du -h "$file" | cut -f1)），打印了它的 SHA-256"
if grep -aqE 'identity_key|MANIFEST|format=usir|PGDMP' "$file"; then
  fail "备份文件里看得到明文"
fi
listing=$(age -d -i "$home/secrets/backup_key" "$file" | tar -tf -)
if grep -q '^secrets/backup_key' <<<"$listing"; then fail "备份里有备份的密钥"; fi
if grep -q '^data/postgres' <<<"$listing"; then fail "备份里有 PostgreSQL 自己的文件"; fi
for part in MANIFEST db.dump .env secrets/synapse/identity_key secrets/backup_recipient; do
  grep -qx "$part" <<<"$listing" || fail "备份里没有 $part"
done
[ -z "$(find "$home/backups" -mindepth 1 -maxdepth 1 -name '.stage.*')" ] ||
  fail "备份做完了，数据库的导出还留在 $home/backups 里"
pass "备份是加密的，里面有数据库的导出、设置和密钥，没有备份的密钥和 PostgreSQL 自己的文件；导出没有留下"
"$home/bin/backup" --verify "$file" >"$work/verify.log" || fail "备份没有通过 --verify"
grep -qx "  SHA-256 $sha" "$work/verify.log" || fail "--verify 给出的 SHA-256 不对"
age-keygen -o "$work/other_key" 2>/dev/null
if "$home/bin/backup" --verify "$file" --key "$work/other_key" >/dev/null 2>&1; then
  fail "别的密钥也通过了 --verify"
fi
pass "--verify 用这台服务器的密钥通过，用别的密钥不通过"
install -m 0400 "$home/secrets/backup_key" "$work/backup_key"
clients ahead
pass "备份之后两个账号继续发消息，用掉一个一次性密钥，设备记下的同步位置超过了备份"

# ---- 3. restore -----------------------------------------------------------------------
compose "$home" down >/dev/null 2>&1
mv "$home" "$moved"
if restore "$work/refused.log" --backup-key "$work/other_key"; then
  fail "用别的密钥恢复成功了"
fi
grep -q '备份文件解不开' "$work/refused.log" || fail "用别的密钥恢复，没有说备份解不开"
status=0
restore "$work/refused.log" --backup-key "$work/backup_key" --domain "other.$(basename "$home").test" ||
  status=$?
[ "$status" = 2 ] && grep -q '服务器名不能改' "$work/refused.log" ||
  fail "换了服务器名的恢复没有被拒绝（退出码 $status）"
[ -e "$home/.restore-unfinished" ] && [ -d "$home/.restore" ] ||
  fail "解开之后被拒绝的恢复，没有留下做了一半的恢复（.restore-unfinished 和 .restore）"
pass "用别的密钥、换了服务器名的恢复都被拒绝，后一次留下了做了一半的恢复"
week_after=$(($(date +%s%3N) + 7 * 86400000))
if ! restore "$work/restore.log" --backup-key "$work/backup_key"; then
  tail -n 40 "$work/restore.log" >&2
  fail "install.sh --restore 没有成功"
fi
grep -q '上次的恢复没有做完' "$work/restore.log" || fail "恢复之前没有先清掉做了一半的恢复"
pass "install.sh --restore 先清掉做了一半的恢复，再从头恢复，自检全部通过"
if grep -q '第一批邀请码' "$work/restore.log"; then fail "恢复后又发了第一批邀请码"; fi
[ "$(key_hashes "$home")" = "$keys" ] || fail "恢复后的密钥和签名密钥和原来的不一样"
cmp -s "$home/secrets/backup_key" "$work/backup_key" || fail "恢复后的备份密钥不是用来恢复的那个"
[ ! -e "$home/.restore" ] && [ ! -e "$home/.restore-unfinished" ] ||
  fail "恢复用的临时目录 .restore 或者没有做完的记号 .restore-unfinished 没有清掉"
# grep >/dev/null, not grep -q: under pipefail a writer cut off by grep's early
# exit would fail the pipe.
"$home/bin/usir-admin" invite list | grep -F "$code" >/dev/null || fail "恢复后找不到备份前发的邀请码"
"$home/bin/usir-admin" config get relay.daily_mib | grep '= 1234 ' >/dev/null ||
  fail "恢复后 relay.daily_mib 不是备份前设的 1234"
pass "恢复后邀请码和可调数值都在，密钥、签名密钥和备份的密钥和原来一样，没有再发第一批邀请码"
[ "$(sql "SELECT count(*) FROM usir_governance_closures
  WHERE state = 'closing' AND dissolves_ts >= $week_after")" = 1 ] ||
  fail "正在关闭的社群，恢复以后没有从头数天数"
[ "$(sql "SELECT count(*) FROM usir_common_tunables WHERE name = 'community.retention_max_days'
  AND value = '300' AND before_value = '365' AND before_until_ts >= $week_after")" = 1 ] ||
  fail "改短的保存期，恢复以后没有重新等 7 天"
pass "备份之后可能撤销过的，恢复以后重新数天数：正在关闭的社群和改短的保存期"
[ "$(sql "SELECT count(*) FROM usir_governance_meta
  WHERE name = 'condition' AND (value::json ->> 'since_ts')::bigint = 1")" = 0 ] ||
  fail "恢复以后，服务器还以为原来那台机器的磁盘和备份说的就是这一台"
clients check
pass "设备带着备份之后的同步位置回来，恢复之后别人发的消息和设备间消息都收到了，一次性密钥没有再发出去"
status=0
restore "$work/refused.log" --backup-key "$work/backup_key" || status=$?
[ "$status" = 2 ] && grep -q '不是空的' "$work/refused.log" ||
  fail "往在用的安装目录里恢复没有被拒绝（退出码 $status）"
pass "往在用的安装目录里再恢复一次被拒绝"
rm -rf "$moved"

# ---- 4. upgrade ---------------------------------------------------------------------------
"$home/bin/usir-admin" config set relay.daily_mib=2048 >/dev/null
before=$(setting USIR_REVISION)
# From an upgrade long ago: it goes, although two are kept.
long_ago=$home/backups/before-upgrade/usir-backup-$(setting USIR_DOMAIN)-20200101T000000Z.tar.age
install -D -m 0600 /dev/null "$long_ago"
if ! USIR_SOURCE_REVISION=$(printf '%040d' 1) bash "$install" --home "$home" >"$work/upgrade.log" 2>&1; then
  tail -n 40 "$work/upgrade.log" >&2
  fail "升级没有成功"
fi
grep -q '升级前的备份：' "$work/upgrade.log" || fail "升级前没有备份"
[ ! -e "$long_ago" ] || fail "很久以前升级时的备份还在"
upgrade=("$home"/backups/before-upgrade/usir-backup-*.tar.age)
[ "${#upgrade[@]}" = 1 ] || fail "backups/before-upgrade 里应该有 1 个备份，有 ${#upgrade[@]} 个"
"$home/bin/backup" --verify "${upgrade[0]}" >/dev/null || fail "升级前的备份没有通过 --verify"
made=$(age -d -i "$home/secrets/backup_key" "${upgrade[0]}" | tar -xOf - MANIFEST |
  sed -n 's/^revision=//p')
[ "$made" = "$before" ] || fail "升级前的备份不是升级前的版本（$before）做的：$made"
[ "$(setting USIR_REVISION)" = "$(printf '%040d' 1)" ] || fail "升级之后记下的版本不对"
pass "版本变了，install.sh 升级前先把升级前的版本备份到 backups/before-upgrade，删掉很久以前的那个，自检全部通过"

# ---- 5. a backup and its key in other hands -------------------------------------------------
# The service account's tokens as hashes: one at a time, another after every start.
service_tokens() {
  compose "$home" exec -T db psql -U synapse -d synapse -Atc \
    "SELECT encode(sha256(token::bytea), 'hex') FROM access_tokens WHERE user_id LIKE '@usir-service:%'"
}

# The hashes of what --new-secrets replaces, never the values.
renewed_hashes() {
  (cd "$home" && sha256sum secrets/{backup_key,backup_recipient,turn_stats_coturn_password} \
    secrets/synapse/{admin_link_key,turn_secret,turn_stats_password,turn_cli_password} \
    secrets/synapse/{macaroon_secret_key,form_secret} data/synapse/*.signing.key \
    data/caddy/caddy/certificates/*/"$(setting USIR_DOMAIN)"/*.key | awk '{print $1}' | sort)
}

# The IDs of the signing keys the server shows to others: the one in use / the old ones.
signing_keys() {
  compose "$home" exec -T synapse curl -fsS http://127.0.0.1:8008/_matrix/key/v2/server |
    python3 -I -c 'import json, sys
keys = json.load(sys.stdin)
print(*keys["verify_keys"], "/", *keys["old_verify_keys"])'
}

# admin_session LINK: how the server answers a link to the back office. The link
# goes in through the standard input, where no process list shows it.
admin_session() {
  sed -n 's/.*#link=\(.*\)/{"v": 1, "link_token": "\1"}/p' <<<"$1" |
    compose "$home" exec -T synapse curl -sS -o /dev/null -w '%{http_code}' --data-binary @- \
      -H 'Content-Type: application/json' http://127.0.0.1:8008/_usir/admin/v1/session
}

# admin_cookie LINK: the session that a link starts, as the header that a browser sends.
admin_cookie() {
  sed -n 's/.*#link=\(.*\)/{"v": 1, "link_token": "\1"}/p' <<<"$1" |
    compose "$home" exec -T synapse curl -sS -o /dev/null -D - --data-binary @- \
      -H 'Content-Type: application/json' http://127.0.0.1:8008/_usir/admin/v1/session |
    sed -n 's/^set-cookie: \([^;]*\).*/Cookie: \1/Ip'
}

# admin_status COOKIE: how the server answers that session.
admin_status() {
  compose "$home" exec -T synapse curl -sS -o /dev/null -w '%{http_code}' -H @- \
    http://127.0.0.1:8008/_usir/admin/v1/session <<<"$1"
}

service=$(service_tokens)
[ "$(wc -l <<<"$service")" = 1 ] || fail "服务账号应该只有一个令牌"
if echo "not-$(setting USIR_DOMAIN)" | "$home/bin/logout-all" >/dev/null 2>&1; then
  fail "没有输入服务器名，bin/logout-all 照样做了"
fi
if ! setting USIR_DOMAIN | "$home/bin/logout-all" >"$work/logout.log" 2>&1; then
  tail -n 40 "$work/logout.log" >&2
  fail "bin/logout-all 没有成功"
fi
grep -q '^做完了：[1-9][0-9]* 个账号的 [1-9][0-9]* 台设备都要重新登录。$' "$work/logout.log" ||
  fail "bin/logout-all 没有说有多少台设备要重新登录"
[ "$(service_tokens | wc -l)" = 1 ] && [ "$(service_tokens)" != "$service" ] ||
  fail "服务账号没有换成一个新的令牌"
pass "bin/logout-all 要输入服务器名才做，说明有多少台设备要重新登录，服务账号换了令牌"

link=$("$home/bin/usir-admin" link --name restore-drill 2>/dev/null)
cookie=$(admin_cookie "$("$home/bin/usir-admin" link --name restore-drill 2>/dev/null)")
[ "$(admin_status "$cookie")" = 200 ] || fail "后台的登录链接用不了"
before=$(renewed_hashes)
signing=$(signing_keys | cut -d' ' -f1)
# Back to the version of the checkout, so that it is an upgrade too: the backup
# before it already goes to the new key.
if ! bash "$install" --home "$home" --new-secrets >"$work/new-secrets.log" 2>&1; then
  tail -n 40 "$work/new-secrets.log" >&2
  fail "install.sh --new-secrets 没有成功"
fi
after=$(renewed_hashes)
[ "$(wc -l <<<"$after")" = "$(wc -l <<<"$before")" ] && [ -z "$(comm -12 <(echo "$before") <(echo "$after"))" ] ||
  fail "install.sh --new-secrets 没有把密钥都换掉"
[ "$(cd "$home" && sha256sum secrets/synapse/{identity,evidence}_key secrets/postgres_password | cut -d' ' -f1)" = \
  "$(sed -n '1p;2p;4p' <<<"$keys")" ] || fail "install.sh --new-secrets 换掉了不能换的密钥"
published=$(signing_keys)
[ "${published%% *}" != "$signing" ] && [[ " ${published#* / } " == *" $signing "* ]] ||
  fail "换了签名密钥之后，服务器给别人看的不是新的那把加上旧的那把"
[ "$(admin_session "$link")" = 401 ] || fail "以前签发的后台链接还能用"
[ "$(admin_status "$cookie")" = 401 ] || fail "用以前的链接登录的，还在后台里"
[ "$(admin_session "$("$home/bin/usir-admin" link --name restore-drill 2>/dev/null)")" = 200 ] ||
  fail "新签发的后台链接用不了"
old_key=("$home"/secrets/backup_key.old-*)
newest=$(find "$home/backups/before-upgrade" -name 'usir-backup-*.tar.age' | sort | tail -n 1)
[ "$newest" != "${upgrade[0]}" ] || fail "带着 --new-secrets 升级之前没有备份"
"$home/bin/backup" --verify "$newest" >/dev/null || fail "新的备份密钥解不开新的备份"
"$home/bin/backup" --verify "${upgrade[0]}" --key "${old_key[0]}" >/dev/null ||
  fail "旧的备份密钥解不开以前的备份"
if "$home/bin/backup" --verify "$newest" --key "${old_key[0]}" >/dev/null 2>&1; then
  fail "旧的备份密钥还解得开新的备份"
fi
pass "install.sh --new-secrets 换掉了后台链接、中继、签名和备份的密钥和证书，自检全部通过，旧的签名公钥还查得到"
clients again
pass "两台设备原来的令牌都用不了，重新登录、接管之后照常收发"
echo "全部通过。"
