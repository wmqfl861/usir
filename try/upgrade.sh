#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# An experiment, not to be merged. upgrade.sh OLD NEW: installs the server of the commit OLD,
# fills it (clients.py), upgrades it to the commit NEW the way its operator does, and looks
# whether all of it still works. Then the backup from before the upgrade is restored by the
# new version, and the same is looked at again. Last a new install of NEW, to compare tables,
# files and settings with. As root, on a throwaway machine.

set -uo pipefail

old=$1 new=$2
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
home=/tmp/usir-install
work=$(mktemp -d /tmp/usir-upgrade.XXXXXX)
git config --global --add safe.directory '*'
bad=0
note() { printf '\n==== %s  %s\n' "$(date -u +%T)" "$*"; }
wrong() {
  printf '没通过 %s\n' "$*"
  bad=$((bad + 1))
}

compose() { docker compose --project-directory "$home" -f "$home/compose.yaml" "$@"; }

# install COMMIT OPTIONS...: what the one-line command does, with the source from the checkout.
install() {
  local commit=$1 tmp
  shift
  tmp=$(mktemp -d)
  git -C "$root" archive "$commit" | tar -x -C "$tmp"
  USIR_SOURCE_REVISION=$(git -C "$root" rev-parse "$commit") USIR_SOURCE_TMP=$tmp \
    bash "$tmp/server/deploy/install.sh" "$@"
}

admin() { "$home/bin/usir-admin" "$@"; }

# clients STEP STATE ...: a step of clients.py in the Synapse container.
clients() {
  local step=$1 state=$2 link status=0
  shift 2
  link=$(admin link --name upgrade 2>/dev/null | grep -o 'http[^ ]*#link=[^ ]*' | head -n 1)
  compose exec -T -u 991:991 synapse python -I -c "$(cat "$root/try/clients.py")" \
    "$step" "$code" "$link" "$@" <"$state" >"$work/$step.json" || status=$?
  return "$status"
}

counts() {
  local t
  for t in $(compose exec -T db psql -U synapse -d synapse -qAtc \
    "SELECT tablename FROM pg_tables WHERE tablename LIKE 'usir\_%' ORDER BY 1"); do
    printf '%s %s\n' "$t" "$(compose exec -T db psql -U synapse -d synapse -qAtc "SELECT count(*) FROM $t" </dev/null)"
  done
}

# shape NAME: the tables, the files and the settings of the server, without its secrets.
shape() {
  local d=$work/shape-$1 left=x before=y
  mkdir -p "$d"
  # Synapse makes some of its indexes in the background after its first start.
  for _ in $(seq 1 24); do
    before=$left
    left=$(compose exec -T db psql -U synapse -d synapse -qAtc "SELECT count(*) FROM background_updates" </dev/null)
    [ "$left" != 0 ] || break
    sleep 10
  done
  echo "$left 件后台的整理没有做完：$(compose exec -T db psql -U synapse -d synapse -qAtc \
    "SELECT string_agg(update_name, ' ') FROM background_updates" </dev/null | cut -c1-300)"
  compose exec -T db pg_dump -s -U synapse synapse | grep -vE '^(--|\\(un)?restrict|$)' >"$d/schema.sql"
  compose exec -T db psql -U synapse -d synapse -qAtc \
    "SELECT rolname, rolsuper, rolcreatedb, rolcanlogin, rolconfig FROM pg_roles WHERE rolname !~ '^pg_' ORDER BY 1" >"$d/roles"
  compose exec -T db psql -U synapse -d synapse -qAtc \
    "SELECT * FROM usir_common_schema_versions ORDER BY 1" >"$d/versions"
  (cd "$home" && find . -xdev \( -path ./data/postgres/\* -o -path ./data/synapse/media\* -o \
    -path ./data/caddy/\* -o -path ./backups/\* -o -path ./data/valkey/\* \) -prune -o \
    -printf '%P %M %U:%G\n' | sed -E 's/[0-9]{8,}/N/g' | sort) >"$d/files"
  (cd "$home" && find .env compose.yaml config bin -type f | sort | while read -r f; do
    printf '#### %s\n' "$f"
    sed -E 's/[A-Za-z0-9+\/_=-]{40,}/<long>/g' "$f"
  done) >"$d/settings"
  compose ps -a --format '{{.Service}} {{.Image}} {{.Status}}' | sed -E 's/Up .*\(/Up (/; s/Up [0-9].*/Up/' | sort >"$d/services"
}

differ() {
  local part
  for part in versions roles files services settings schema.sql; do
    if diff -U1 "$work/shape-$1/$part" "$work/shape-$2/$part" >"$work/diff"; then
      echo "一样  $part（$1、$2）"
    else
      echo "不一样  $part（$1 → $2，$(grep -c '^[-+][^-+]' "$work/diff") 行）"
      grep -vE '^(---|\+\+\+|@@)' "$work/diff" | cut -c1-220 | head -n 60
    fi
  done
}

note "install $old: $(git -C "$root" log -1 --format='%ci %s' "$old" | cut -c1-100)"
install "$old" --domain usir-install.test --tls internal --home "$home" --invites 3 >"$work/old.log" 2>&1 ||
  { tail -n 60 "$work/old.log" && echo "旧版今天装不上" && exit 3; }
tail -n 12 "$work/old.log" | cut -c1-160
code=$(admin invite create --count 1 --max-uses 12 --days 30 --name upgrade 2>/dev/null)
admin config set relay.daily_mib=1234 >/dev/null || wrong "config set"
# All of clients.py's accounts come from one address, where five an hour are allowed.
admin config set auth.registrations_per_hour=1000 >/dev/null || wrong "config set"

note "fill it"
echo '{}' >"$work/empty.json"
clients before "$work/empty.json" || { wrong "旧版自己放不进数据"; exit 4; }
cp "$work/before.json" "$work/state.json"
counts >"$work/counts-before"
"$home/bin/backup" --to "$work/backups" >"$work/backup.log" 2>&1 || { tail -n 20 "$work/backup.log"; wrong "旧版做备份"; }

note "upgrade to $new"
s=0
if [ -x "$home/bin/upgrade" ]; then
  admin upgrade --ref "$new" >"$work/new.log" 2>&1 || s=$?
fi
# GitHub says 403 to an address that asked it often enough within the hour, and the addresses of
# its own machines do. Then the same script, from the checkout. So do versions without the command.
if [ ! -s "$work/new.log" ] || grep -q '取不到版本' "$work/new.log"; then
  s=0
  echo "the source comes from the checkout"
  install "$new" --home "$home" >"$work/new.log" 2>&1 || s=$?
fi
if [ "$s" != 0 ]; then
  tail -n 80 "$work/new.log" | cut -c1-220
  compose logs --no-color --tail 60 synapse 2>&1 | cut -c1-240
  wrong "升级没有成功（$s）"
else
  grep -E '通过|警告|注意|！|没' "$work/new.log" | cut -c1-200 | head -n 60
fi

note "after the upgrade"
[ "$(admin config get relay.daily_mib 2>/dev/null | grep -c 1234)" -ge 1 ] || { admin config get 2>&1 | grep -n relay | head -n 5; wrong "调过的数值没有留下"; }
echo "邀请码 $(admin invite list 2>/dev/null | grep -cE '[A-Z0-9]{4}-[A-Z0-9]{4}-[A-Z0-9]{4}') 个"
counts >"$work/counts-after"
echo "表里的行数，升级前 → 升级后："
join -a 1 -a 2 -e - -o 0,1.2,2.2 "$work/counts-before" "$work/counts-after" | awk '$2 != $3'
clients after "$work/state.json" || wrong "升级以后"
shape upgraded
compose logs --no-color synapse 2>/dev/null | grep -E ' (ERROR|CRITICAL) |Traceback' | cut -c1-260 | sort | uniq -c | sort -rn | head -n 15

note "restore the old backup with the new version"
file=$(ls "$work"/backups/usir-backup-*.tar.age | tail -n 1)
compose down -t 20 >/dev/null 2>&1
mv "$home" "$home.upgraded"
if install "$new" --restore "$file" --backup-key "$home.upgraded/secrets/backup_key" --home "$home" >"$work/restore.log" 2>&1; then
  grep -E '警告|注意|！' "$work/restore.log" | cut -c1-200 | head -n 20
  clients after "$work/state.json" again || wrong "恢复以后"
  shape restored
else
  tail -n 60 "$work/restore.log" | cut -c1-220
  wrong "新版恢复不了旧版的备份"
fi

note "a new install, to compare with"
compose down -t 20 >/dev/null 2>&1
rm -rf "$home"
install "$new" --domain usir-install.test --tls internal --home "$home" --invites 3 >"$work/fresh.log" 2>&1 ||
  { tail -n 40 "$work/fresh.log"; wrong "新装"; }
shape fresh
differ fresh upgraded
[ ! -d "$work/shape-restored" ] || differ upgraded restored
compose down -t 5 >/dev/null 2>&1

note "$bad 处没通过"
[ "$bad" = 0 ]
