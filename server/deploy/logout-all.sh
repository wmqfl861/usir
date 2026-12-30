#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Makes every device of every account log in again on the U社 server installed
# in the directory above this script, and ends the sessions of the back office.
# install.sh copies it to <USIR_HOME>/bin/logout-all, next to logout-all.sql.
# It is for the day when a copy of the database may be in other hands: Synapse
# keeps the access token of every device in it, and whoever has one acts as
# that device. Run it as root:
#
#   /opt/usir/bin/logout-all [--yes]
#
# It says how many devices that is and what it costs their users, and goes on
# only when the server's name is typed in. Synapse is stopped for a moment,
# because it keeps tokens in memory; the other containers run on. The service
# account needs nothing here: it takes a new token at every start of Synapse
# (usir_synapse.common.service).
#
# After a restore from an old backup, in which devices logged out since are
# logged in again, install.sh --restore --logout-all does the same before
# Synapse starts. README.md next to this file has the whole of it.

set -euo pipefail
umask 077
# Whatever language the machine is set to (install.sh says why).
export LC_ALL=C.UTF-8

# install.sh's mark of a restore not finished (its RESTORE_MARK).
RESTORE_MARK=.restore-unfinished

say() { printf '==> %s\n' "$*"; }
warn() { printf '注意：%s\n' "$*" >&2; }
die() {
  printf '错误：%s\n' "$1" >&2
  exit "${2:-1}"
}

usage() {
  cat <<'EOT'
用法：sudo /opt/usir/bin/logout-all [--yes]

让这台 U社 服务器上所有账号的所有设备都重新登录，后台的会话也一起退出。怀疑数据库或者备份落到
别人手里时用：里面有每台设备的访问令牌，拿着它就能冒充那台设备。先列出有多少台设备、对用户有
什么影响，输入服务器名才继续。Synapse 要停一小会儿，其他容器照常运行。

  --yes       不问，直接做
  --home DIR  安装目录，默认是这个脚本所在目录的上一级
  -h, --help  显示这段说明
EOT
}

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
HOME_DIR=$(dirname "$here")
YES=0

parse_args() {
  while [ $# -gt 0 ]; do
    case $1 in
      --yes)
        YES=1
        shift
        ;;
      --home)
        [ $# -ge 2 ] || die "$1 后面要跟一个值" 2
        HOME_DIR=$2
        shift 2
        ;;
      -h | --help)
        usage
        exit 0
        ;;
      *) die "不认识的选项 $1（--help 看用法）" 2 ;;
    esac
  done
}

# A value stored by install.sh in .env, written as KEY='value'.
setting() {
  sed -n "s/^$1='\\(.*\\)'\$/\\1/p" "$HOME_DIR/.env" | tail -n 1
}

compose() {
  docker compose --project-directory "$HOME_DIR" -f "$HOME_DIR/compose.yaml" "$@"
}

running() {
  [ -n "$(compose ps -q --status running "$1" 2>/dev/null)" ]
}

# How many accounts and devices have a token that still works, the service
# account aside, and how many accounts log in with a phone number. Without its
# own input, compose exec would read the answer that confirm waits for.
count() {
  compose exec -T db psql -U synapse -d synapse -At -F ' ' -c "
    SELECT count(DISTINCT user_id), count(DISTINCT (user_id, device_id)),
      (SELECT count(*) FROM usir_auth_identities WHERE kind = 'phone')
    FROM access_tokens
    WHERE (valid_until_ms IS NULL OR valid_until_ms > extract(epoch FROM now()) * 1000)
      AND user_id NOT LIKE '@usir-service:%'" </dev/null
}

confirm() {
  local answer
  echo "这会让 $DOMAIN 上 $ACCOUNTS 个账号的 $DEVICES 台设备都要重新登录："
  echo "  - 每个人用原来的方式再登录一次。聊天记录还在手机上，请告诉用户不要卸载 App"
  echo "  - 收不到验证码的人（换了号码、邮箱停用了）从此登录不了"
  echo "  - 开了登录保护口令又忘了的人，要由你核实后关掉：usir-admin login-guard remove"
  if [ "$PHONES" -gt 0 ]; then
    echo "  - $PHONES 个账号用手机号登录，都要收短信。每天最多发 auth.sms_daily_budget 条（默认 200），不够就先调高"
  fi
  echo "  - 后台要重新签发登录链接。Synapse 停一小会儿，这时谁也连不上"
  [ "$YES" = 0 ] || return 0
  printf '输入服务器名 %s 继续：' "$DOMAIN"
  read -r answer || answer=""
  [ "$answer" = "$DOMAIN" ] || die "没有输入服务器名，什么也没有改"
}

# Whatever happens in between, a server that was running runs again.
START=0

start_synapse() {
  START=0
  say "启动 Synapse"
  compose up -d --wait --wait-timeout 300 synapse >/dev/null ||
    die "Synapse 没有启动：cd $HOME_DIR && docker compose logs synapse"
}

cleanup() {
  if [ "$START" = 1 ]; then start_synapse; fi
}

logout_all() {
  [ -r "$HOME_DIR/.env" ] && [ -r "$HOME_DIR/compose.yaml" ] ||
    die "$HOME_DIR 里没有装好的 U社 服务器（--home 给出安装目录）" 2
  [ ! -e "$HOME_DIR/$RESTORE_MARK" ] ||
    die "$HOME_DIR 里上次从备份恢复还没有做完（有 $RESTORE_MARK）：用同样的 install.sh --restore 和 --backup-key 再运行一次，加上 --logout-all" 2
  DOMAIN=$(setting USIR_DOMAIN)
  [ -n "$DOMAIN" ] || die "$HOME_DIR/.env 里没有服务器名"
  running db || die "数据库没有在运行：cd $HOME_DIR && docker compose up -d db"
  read -r ACCOUNTS DEVICES PHONES <<<"$(count)"
  [[ "$ACCOUNTS $DEVICES $PHONES" =~ ^[0-9]+\ [0-9]+\ [0-9]+$ ]] || die "读不到数据库里的设备"
  confirm
  trap cleanup EXIT
  if running synapse; then
    START=1
    say "停下 Synapse"
    compose stop synapse >/dev/null 2>&1 || die "Synapse 停不下来：cd $HOME_DIR && docker compose ps"
  fi
  say "让所有设备的令牌失效"
  compose exec -T db psql -U synapse -d synapse --quiet --no-psqlrc --single-transaction \
    --set ON_ERROR_STOP=1 <"$here/logout-all.sql" >/dev/null ||
    die "数据库没有改（见上面 psql 的输出），所有设备照旧登录着"
  if [ "$START" = 1 ]; then
    start_synapse
  else
    warn "Synapse 本来就没有在运行，没有启动它：cd $HOME_DIR && docker compose up -d"
  fi
  echo
  echo "做完了：$ACCOUNTS 个账号的 $DEVICES 台设备都要重新登录。"
  echo "  以前的备份里还有旧的令牌。现在就做一个新的：$HOME_DIR/bin/backup。以后要是从旧的备份恢复，给 install.sh 加上 --logout-all"
  echo "  备份连同它的密钥都落到了别人手里时，还有别的密钥要换：见 README.md 的“数据库或备份落到别人手里”"
}

main() {
  parse_args "$@"
  [ "$(id -u)" = 0 ] || die "要用 root 运行：sudo $0" 2
  logout_all
}

main "$@"
