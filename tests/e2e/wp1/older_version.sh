#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Whether a server of an older version comes up to this one with everything that is on it.
# As root, on a throwaway machine, with the whole history of this repository:
#
#   sudo bash tests/e2e/wp1/older_version.sh 12
#
# 1. The server of version 12 (server/deploy/RELEASES.md), installed by the script of the
#    commit that brought it, as the official server is: with the community directory, the
#    website, the push gateway and every other option that needs nobody to answer.
# 2. older_version.py puts on it what users and the operator do, and the website gets an
#    announcement. bin/backup makes a backup.
# 3. `usir-admin upgrade`, the command that came with version 12, to the commit that is
#    checked out here. It is given the options that version 12 did not have yet.
# 4. older_version.py looks at everything and goes on with it.
# 5. This version restores the backup of version 12, and the same again.
# 6. A new installation of this version with the same options: the server that came from
#    version 12 must be like it. The same tables and columns, database roles, files with their
#    rights, services and settings.
#
# GitHub is not asked: what the scripts want from it comes from the checkout (github).
# Version 8 was the first with that command. About ten minutes, half of them for
# compiling the directory. It prints no secret and no invite code.

set -euo pipefail

version=${1:?usage: older_version.sh <number of an older version>}
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
home=/tmp/usir-older
domain=usir-install.test
work=$(mktemp -d /tmp/usir-older-work.XXXXXX)
said="一条在旧版上写的公告"
bad=0

say() { printf '\n==> %s  %s\n' "$(date -u +%T)" "$*"; }
pass() { printf '通过  %s\n' "$*"; }
# Goes on, so that one run shows everything that is wrong.
wrong() {
  printf '没通过 %s\n' "$*"
  bad=$((bad + 1))
}
fail() {
  printf '没通过 %s\n' "$*" >&2
  exit 1
}

git() { command git -c "safe.directory=$root" -C "$root" "$@"; }
compose() { docker compose --project-directory "$home" -f "$home/compose.yaml" "$@"; }
# ask SERVICE USER DATABASE STATEMENT
ask() { compose exec -T "$1" psql -U "$2" -d "$3" -v ON_ERROR_STOP=1 -qAtc "$4" </dev/null; }

finish() {
  local status=$?
  if [ -f "$home/compose.yaml" ]; then
    if [ "$status" != 0 ]; then
      say "日志"
      compose logs --no-color --no-log-prefix --tail 60 synapse directory 2>&1 | cut -c1-300 || true
    fi
    compose down -v -t 5 >/dev/null 2>&1 || true
  fi
  rm -rf "$work" "$home" "$home.upgraded"
  exit "$status"
}

# ---- The versions ----------------------------------------------------------------------

# The commit that brought version $1: the first in which release.json has that number.
brought() {
  local commit file=server/synapse-modules/usir_synapse/release.json
  for commit in $(git log --reverse --format=%H -- "$file"); do
    if [ "$(git show "$commit:$file" | jq .release)" = "$1" ]; then
      echo "$commit"
      return 0
    fi
  done
  fail "找不到第 $1 版：没有这个编号，或者这里没有全部历史（git fetch --unshallow）"
}

# A curl that answers for GitHub about the commits of this checkout, as install.sh --ref asks.
# The real one answers an address sixty times an hour, and the machines that run GitHub's
# actions share theirs.
github() {
  mkdir "$work/bin"
  cat >"$work/bin/curl" <<EOF
#!/usr/bin/env bash
url=\${!#}
git=(git -c 'safe.directory=$root' -C '$root')
case \$url in
  https://api.github.com/repos/*/commits/*) "\${git[@]}" rev-parse "\${url##*/}" ;;
  https://codeload.github.com/*) "\${git[@]}" archive --format=tar.gz --prefix=usir/ "\${url##*/}" ;;
  *) exec $(command -v curl) "\$@" ;;
esac
EOF
  chmod 0755 "$work/bin/curl"
  export PATH="$work/bin:$PATH"
}

# ---- A server ---------------------------------------------------------------------------

# run LOG COMMAND...: the output goes to $work/LOG, and is shown when the command fails.
run() {
  local log=$work/$1
  shift
  "$@" >"$log" 2>&1 </dev/null || {
    local status=$?
    tail -n 80 "$log" | cut -c1-300
    return "$status"
  }
}

# install COMMIT OPTION...: downloads the script of this commit and runs it, as an operator
# does. Then the server's parts know the certificates that the ingress proxy gives itself
# (--tls internal): Synapse asks the directory over HTTPS, and the directory asks Synapse.
install() {
  local commit=$1
  shift
  git show "$commit:server/deploy/install.sh" >"$work/install.sh"
  bash "$work/install.sh" --ref "$commit" --home "$home" "$@"
}

trust() {
  local own=$home/data/caddy/caddy/pki/authorities/local/root.crt service
  cat /etc/ssl/certs/ca-certificates.crt "$own" >"$work/ca.crt"
  {
    echo "services:"
    for service in synapse directory; do
      printf '  %s: {volumes: ["%s:/etc/ssl/certs/ca-certificates.crt:ro"]}\n' "$service" "$work/ca.crt"
    done
  } >"$work/trust.yaml"
  chmod 0755 "$work"
  chmod 0644 "$work/ca.crt"
  docker compose --project-directory "$home" -f "$home/compose.yaml" -f "$work/trust.yaml" \
    up -d --wait --wait-timeout 180 synapse directory >/dev/null 2>&1 ||
    fail "Synapse 或者目录重启以后没有起来"
}

# The options of an installation, all but those that somebody would have to answer to: the
# cloud storage for backups. No mail server answers either, which takes nothing but the mail.
make_options() {
  openssl rand -hex 16 >"$work/secret"
  openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$work/apns.p8" 2>/dev/null
  options=(
    --domain "$domain" --tls internal --invites 3
    --smtp-host "mail.$domain" --smtp-security tls --smtp-user codes
    --smtp-password-file "$work/secret" --mail-from "U社 <codes@$domain>"
    --operator-email "operator@$domain"
    --google-client-ids 1-web.apps.googleusercontent.com
    --apple-client-ids "test.usir-install.app,test.usir-install.web"
    --sms-url http://127.0.0.1:18990/send --sms-token-file "$work/secret" --sms-signature U社测试
    --push-domain "push.$domain" --push-contact "push@$domain" --push-apns-key-file "$work/apns.p8"
    --push-apns-key-id AAAAAAAAAA --push-apns-team-id BBBBBBBBBB
    --directory-domain "directory.$domain"
    --site-domain "www.$domain" --site-google-client-id 1-web.apps.googleusercontent.com
    --site-apple-client-id test.usir-install.web
    --admin-from 127.0.0.1,203.0.113.0/24
    --backup-daily 03:30 --backup-keep 5
  )
  # What the older version knows, by its --help, and what came later.
  local n script
  script=$(git show "$older:server/deploy/install.sh")
  known=() later=()
  for ((n = 0; n < ${#options[@]}; n += 2)); do
    if grep -q -e "^  ${options[n]} " <<<"$script"; then
      known+=("${options[@]:n:2}")
    else
      later+=("${options[@]:n:2}")
    fi
  done
}

# clients fill|look STATE: a step of older_version.py. What it found goes to $work/STEP.json.
clients() {
  local here=$root/tests/e2e/wp1 link
  link=$("$home/bin/usir-admin" link --name older 2>/dev/null | grep -o 'http[^ ]*#link=[^ ]*' | head -n 1)
  compose exec -T -u 991:991 synapse python -I -c "$(cat "$here/older_version.py")" \
    "$(cat "$here/restore_clients.py")" "$1" "$code" "$link" <"$2" >"$work/$1.json"
}

# What the operator wrote for the website, on the page of the announcements.
website() {
  local page
  page=$(curl -sS --cacert "$work/ca.crt" --resolve "www.$domain:443:127.0.0.1" "https://www.$domain/announcements") ||
    page=""
  if grep -qF "$said" <<<"$page"; then pass "官网上还有以前写的公告"; else wrong "官网上没有以前写的公告"; fi
}

look() {
  local value
  clients look "$work/fill.json" || wrong "$1，有的东西不对，见上面"
  website
  value=$("$home/bin/usir-admin" config get relay.daily_mib)
  if [[ $value == *1234* ]]; then
    pass "以前调过的数值还是那样"
  else
    wrong "以前调过的数值没有留下"
  fi
}

# ---- What two servers have to have in common ---------------------------------------------

# columns SERVICE USER DATABASE: every line of its tables, indexes and rights, in an order that
# does not depend on when each came.
columns() {
  compose exec -T "$1" pg_dump -s -U "$2" "$3" </dev/null |
    grep -vE '^(--|\\(un)?restrict|$)' | sed 's/,$//' | sort
}

# shape NAME: what the server is made of, without its secrets and its data.
shape() {
  local to=$work/shape-$1 left
  mkdir "$to"
  # Synapse makes some of its indexes in the background after its first start.
  for _ in $(seq 60); do
    left=$(ask db synapse synapse "SELECT count(*) FROM background_updates")
    [ "$left" != 0 ] || break
    sleep 5
  done
  [ "$left" = 0 ] || wrong "Synapse 五分钟里没有整理完它的数据库"
  columns db synapse synapse >"$to/数据库"
  columns directory-db postgres directory >"$to/目录的数据库"
  ask db synapse synapse "SELECT * FROM usir_common_schema_versions ORDER BY 1" >"$to/数据库各部分的版本"
  ask db synapse synapse "SELECT rolname, rolsuper, rolcreatedb, rolcanlogin, rolconfig FROM pg_roles
    WHERE rolname !~ '^pg_' ORDER BY 1" >"$to/数据库的角色"
  # Numbers of eight digits and more are times and hashes in names.
  (cd "$home" && find . -xdev \( -path './data/postgres/*' -o -path './data/directory-db/*' \
    -o -path './data/synapse/media*' -o -path './data/caddy/*' -o -path './data/valkey/*' \
    -o -path './data/site/*' -o -path './backups/*' \) -prune -o -printf '%P %M %U:%G\n' |
    sed -E 's/[0-9]{8,}/N/g' | sort) >"$to/文件"
  (cd "$home" && find .env compose.yaml config bin -type f | sort | while read -r file; do
    printf '# %s\n' "$file"
    # The keys, and the name that the directory knows one of them by.
    sed -E 's/[A-Za-z0-9+/_=-]{40,}/<key>/g; s/^"[A-Za-z0-9_-]{16}" = "<key>"$/<name> = "<key>"/' "$file"
  done) >"$to/设置"
  compose ps -a --format '{{.Service}} {{.Image}} {{.State}} {{.Health}}' | sort >"$to/服务"
}

# alike NAME NAME WHAT
alike() {
  local part same=1
  for part in 数据库 目录的数据库 数据库各部分的版本 数据库的角色 文件 设置 服务; do
    if ! diff -U 0 "$work/shape-$1/$part" "$work/shape-$2/$part" >"$work/diff"; then
      wrong "$3，$part 和新装的不一样（- 是新装的）："
      grep -E '^[-+]' "$work/diff" | sed 1,2d | cut -c1-200 | head -n 40
      same=0
    fi
  done
  if [ "$same" = 1 ]; then pass "$3，和新装的一样：表、角色、文件、设置和服务"; fi
}

# ---- The run -------------------------------------------------------------------------------

[ "$(id -u)" = 0 ] || fail "要用 root 运行"
[ ! -e "$home" ] || fail "$home 已经有了"
trap finish EXIT
umask 022
this=$(git rev-parse HEAD)
older=$(brought "$version")
github
make_options

say "装第 $version 版：$(git log -1 --format='%h %cs %s' "$older")"
run old.log install "$older" "${known[@]}" || fail "第 $version 版现在装不上了"
trust
"$home/bin/usir-admin" config set relay.daily_mib=1234 >/dev/null
# All accounts here come from one address, for which there are five an hour.
"$home/bin/usir-admin" config set auth.registrations_per_hour=1000 >/dev/null

say "在上面放东西"
code=$("$home/bin/usir-admin" invite create --count 1 --max-uses 20 --days 30 --name older)
echo '{}' >"$work/nothing.json"
clients fill "$work/nothing.json" || fail "第 $version 版上放不进东西，见上面"
git archive "$older" web/site/content | tar -x -C "$work"
printf '\n%s\n' "$said" | tee -a "$work"/web/site/content/*/announcements.md >/dev/null
run site.log "$home/bin/publish-site" --text "$work/web/site/content" --app-store-id 1234567890 ||
  fail "第 $version 版上写不了官网的公告"
run backup.log "$home/bin/backup" --to "$work/backups" || fail "第 $version 版做不了备份"

say "升级"
run new.log "$home/bin/usir-admin" upgrade --ref "$this" "${later[@]}" ||
  fail "第 $version 版升不上来，见上面"
trust
look "升级以后"
shape upgraded

say "用新版恢复第 $version 版的备份"
compose down -t 20 >/dev/null 2>&1
mv "$home" "$home.upgraded"
if run restore.log install "$this" --restore "$work"/backups/usir-backup-*.tar.age \
  --backup-key "$home.upgraded/secrets/backup_key" "${later[@]}"; then
  trust
  look "恢复以后"
  shape restored
else
  wrong "新版恢复不了第 $version 版的备份，见上面"
fi

say "新装一台，比一比"
compose down -t 20 >/dev/null 2>&1
rm -rf "$home"
run fresh.log install "$this" "${options[@]}" || fail "新版装不上，见上面"
trust
shape fresh
alike fresh upgraded "从第 $version 版升上来的"
if [ -d "$work/shape-restored" ]; then alike fresh restored "从第 $version 版的备份恢复的"; fi

[ "$bad" = 0 ] || fail "第 $version 版：$bad 处不对"
say "第 $version 版升得上来，什么都在"
