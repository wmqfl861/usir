#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# One-click install of a U社 server on a fresh Debian 12/13 or Ubuntu
# 22.04/24.04 machine, and its upgrade: run it again from a newer version (with
# no options it keeps those of the last run). README.md next to this file says
# what the server needs (DNS records, open ports) and what gets installed.
#
#   curl -fsSLO https://raw.githubusercontent.com/wmqfl861/usir/main/server/deploy/install.sh
#   sudo bash install.sh --domain hs1.example.org
#
# Outside a checkout of the repository it downloads the source of --ref
# (default main) from GitHub and runs the install.sh in there. It writes
# everything under --home (default /opt/usir), installs Docker from Docker's own
# apt repository when Docker is missing, and links /usr/local/bin/usir-admin.
# Secrets are generated here, kept in files under <home>/secrets and never
# printed; the only things printed once are the first invite codes.

set -euo pipefail
umask 022

REPOSITORY=wmqfl861/usir
DEFAULT_REF=main
DEFAULT_HOME=/opt/usir
DEFAULT_INVITES=5
INVITE_DAYS=30
# Fixed by the images: Synapse's user, postgres in postgres:*-alpine, nogroup
# in the coturn image, valkey in the valkey image.
SYNAPSE_UID=991
POSTGRES_UID=70
COTURN_GID=65534
VALKEY_UID=999
# Ports on the host: the ingress proxy (80, 443), the relay (3478) and, on
# 127.0.0.1, Caddy's health check, PostgreSQL, Synapse, the relay's statistics
# (6390) and the relay's command line (5766).
TCP_PORTS="80 443 3478 2080 5432 8008 6390 5766"
UDP_PORTS="3478"
# coturn's traffic reports, the one channel pattern both users of the relay's
# statistics may use (usir_synapse.relay.traffic.TRAFFIC_PATTERN).
TRAFFIC_PATTERN='turn/realm/*/user/*/allocation/*/traffic'

usage() {
  cat <<'EOF'
用法：sudo bash install.sh --domain <服务器名> [选项]

第一次安装要给 --domain。以后再运行（升级，或者改某个选项）不用再给，沿用上次的设置。

  --domain NAME           服务器名，也是网址和中继的地址，比如 hs1.example.org。装好后不能再改
  --tls acme|internal     acme（默认）：向 Let's Encrypt 申请证书。internal：Caddy 自签，只用于测试
  --public-ip ADDR        中继对外的 IPv4 地址。默认取域名的 A 记录
  --home DIR              安装目录，默认 /opt/usir。以后运行时也要给同样的值
  --invites N             第一次安装时发放的邀请码个数，默认 5，每个能用 1 次，30 天内有效
  --smtp-host HOST        发邮箱验证码用的 SMTP 服务器。不给就不开放邮箱注册
  --smtp-port PORT        默认按 --smtp-security：starttls 587，tls 465
  --smtp-security MODE    starttls（默认）或 tls。不加密的发信不支持
  --smtp-user USER        SMTP 的用户名
  --smtp-password-file F  存着 SMTP 密码的文件。密码不要写在命令行上
  --mail-from ADDR        发件人，比如 "U社 <codes@example.org>"
  --no-smtp               去掉以前设置的邮件服务器
  --ref REF               不在仓库里运行时下载哪个版本：分支、标签或提交，默认 main
  --check                 不安装，只对装好的服务器做一遍自检
  -h, --help              显示这段说明
EOF
}

say() { printf '==> %s\n' "$*"; }
warn() { printf '注意：%s\n' "$*" >&2; }
die() {
  printf '错误：%s\n' "$1" >&2
  exit "${2:-1}"
}

here=$(cd "$(dirname "${BASH_SOURCE[0]:-.}")" && pwd)
root=$(cd "$here/../.." && pwd)

# ---- Running from a downloaded install.sh: fetch the source first --------------

in_source_tree() {
  [ -f "$here/compose.yaml" ] &&
    [ -f "$root/server/synapse-modules/usir_synapse/__init__.py" ] &&
    [ -f "$root/server/deploy/dev/synapse/baseline.yaml" ] &&
    [ -f "$root/web/admin/Dockerfile" ]
}

bootstrap() {
  local ref=$DEFAULT_REF previous="" arg sha tmp
  for arg in "$@"; do
    [ "$previous" = --ref ] && ref=$arg
    previous=$arg
  done
  [[ $ref =~ ^[A-Za-z0-9._/-]+$ ]] || die "--ref 的值不对：$ref" 2
  command -v curl >/dev/null || die "需要 curl：apt-get install -y curl"
  command -v tar >/dev/null || die "需要 tar"
  say "下载 U社 服务器的源码（$ref）"
  sha=$(curl -fsSL -H 'Accept: application/vnd.github.sha' \
    "https://api.github.com/repos/$REPOSITORY/commits/$ref") ||
    die "在 GitHub 上找不到版本 $ref"
  [[ $sha =~ ^[0-9a-f]{40}$ ]] || die "GitHub 返回的提交编号不对"
  tmp=$(mktemp -d)
  curl -fsSL "https://codeload.github.com/$REPOSITORY/tar.gz/$sha" |
    tar -xz --strip-components=1 -C "$tmp" || die "源码下载失败"
  USIR_SOURCE_REVISION=$sha USIR_SOURCE_TMP=$tmp exec bash "$tmp/server/deploy/install.sh" "$@"
}

if ! in_source_tree; then
  bootstrap "$@"
fi
if [ -n "${USIR_SOURCE_TMP:-}" ]; then
  trap 'rm -rf "$USIR_SOURCE_TMP"' EXIT
fi

# ---- Options ------------------------------------------------------------------

HOME_DIR=$DEFAULT_HOME
CHECK_ONLY=0
NO_SMTP=0
SMTP_PASSWORD_FILE=""
declare -A ARG=()

parse_args() {
  while [ $# -gt 0 ]; do
    case $1 in
      --domain | --tls | --public-ip | --invites | --smtp-host | --smtp-port | --smtp-security | \
        --smtp-user | --mail-from)
        [ $# -ge 2 ] || die "$1 后面要跟一个值" 2
        ARG[$1]=$2
        shift 2
        ;;
      --home)
        [ $# -ge 2 ] || die "$1 后面要跟一个值" 2
        HOME_DIR=$2
        shift 2
        ;;
      --smtp-password-file)
        [ $# -ge 2 ] || die "$1 后面要跟一个值" 2
        SMTP_PASSWORD_FILE=$2
        shift 2
        ;;
      --ref)
        [ $# -ge 2 ] || die "$1 后面要跟一个值" 2
        shift 2
        ;;
      --no-smtp)
        NO_SMTP=1
        shift
        ;;
      --check)
        CHECK_ONLY=1
        shift
        ;;
      -h | --help)
        usage
        exit 0
        ;;
      *) die "不认识的选项 $1（--help 看用法）" 2 ;;
    esac
  done
}

# A value that install.sh stored in .env last time, written as KEY='value'.
stored() {
  [ -r "$HOME_DIR/.env" ] || return 0
  sed -n "s/^$1='\\(.*\\)'\$/\\1/p" "$HOME_DIR/.env" | tail -n 1
}

# The option given now, else the stored value, else the default.
pick() {
  local option=$1 key=$2 default=${3:-} value
  if [ -n "${ARG[$option]+set}" ]; then
    printf '%s' "${ARG[$option]}"
    return
  fi
  value=$(stored "$key")
  printf '%s' "${value:-$default}"
}

valid_ipv4() {
  local ip=$1 part parts
  [[ $ip =~ ^([0-9]{1,3}\.){3}[0-9]{1,3}$ ]] || return 1
  IFS=. read -r -a parts <<<"$ip"
  for part in "${parts[@]}"; do
    [ "$((10#$part))" -le 255 ] || return 1
  done
}

# No quotes, backslashes or line breaks: values are written into .env between
# single quotes and into YAML between double quotes.
plain() { [[ $1 != *[\'\"\\]* && $1 != *$'\n'* ]]; }

load_settings() {
  [[ $HOME_DIR =~ ^/[A-Za-z0-9._/-]+$ ]] || die "--home 要写成绝对路径，只用字母、数字和 ._/-" 2
  local stored_domain
  stored_domain=$(stored USIR_DOMAIN)
  DOMAIN=$(pick --domain USIR_DOMAIN)
  DOMAIN=${DOMAIN,,}
  [ -n "$DOMAIN" ] || die "第一次安装要用 --domain 给出服务器名（--help 看用法）" 2
  if [ -n "$stored_domain" ] && [ "$DOMAIN" != "$stored_domain" ]; then
    die "这里装的是 $stored_domain，服务器名装好后不能改。要装另一台，换一个 --home" 2
  fi
  [ "${#DOMAIN}" -le 253 ] &&
    [[ $DOMAIN =~ ^([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]([a-z0-9-]{0,61}[a-z0-9])?$ ]] ||
    die "服务器名要是一个域名，比如 hs1.example.org：$DOMAIN" 2

  TLS=$(pick --tls USIR_TLS acme)
  case $TLS in acme | internal) ;; *) die "--tls 只能是 acme 或 internal" 2 ;; esac

  PUBLIC_IP=$(pick --public-ip USIR_PUBLIC_IP)
  [ -z "$PUBLIC_IP" ] || valid_ipv4 "$PUBLIC_IP" || die "--public-ip 要是一个 IPv4 地址：$PUBLIC_IP" 2

  INVITES=${ARG[--invites]:-$DEFAULT_INVITES}
  [[ $INVITES =~ ^[0-9]+$ ]] && [ "$INVITES" -le 100 ] || die "--invites 要是 0 到 100 之间的整数" 2

  if [ "$NO_SMTP" = 1 ]; then
    SMTP_HOST="" SMTP_PORT="" SMTP_SECURITY="" SMTP_USER="" MAIL_FROM=""
  else
    SMTP_HOST=$(pick --smtp-host USIR_SMTP_HOST)
    SMTP_SECURITY=$(pick --smtp-security USIR_SMTP_SECURITY starttls)
    SMTP_USER=$(pick --smtp-user USIR_SMTP_USER)
    MAIL_FROM=$(pick --mail-from USIR_MAIL_FROM)
    local default_port
    # Mail is sent encrypted only (threat model wp1-login): "none" is for the
    # dev environment's Mailpit.
    case $SMTP_SECURITY in
      starttls) default_port=587 ;;
      tls) default_port=465 ;;
      *) die "--smtp-security 只能是 starttls 或 tls：验证码不能不加密地发出去" 2 ;;
    esac
    SMTP_PORT=$(pick --smtp-port USIR_SMTP_PORT "$default_port")
  fi
  if [ -n "$SMTP_HOST" ]; then
    [[ $SMTP_HOST =~ ^[A-Za-z0-9.-]+$ ]] || die "--smtp-host 要是一个主机名：$SMTP_HOST" 2
    [[ $SMTP_PORT =~ ^[0-9]+$ ]] && [ "$SMTP_PORT" -ge 1 ] && [ "$SMTP_PORT" -le 65535 ] ||
      die "--smtp-port 要是端口号" 2
    [ -n "$MAIL_FROM" ] || die "有 --smtp-host 时要用 --mail-from 给出发件人" 2
    plain "$MAIL_FROM" && [[ $MAIL_FROM == *@* ]] ||
      die "--mail-from 要像 \"U社 <codes@example.org>\"，不能带引号和反斜杠" 2
    [ -z "$SMTP_USER" ] || { plain "$SMTP_USER" && [[ $SMTP_USER != *[[:space:]]* ]]; } ||
      die "--smtp-user 里不能有空格、引号和反斜杠" 2
    if [ -n "$SMTP_USER" ] && [ -z "$SMTP_PASSWORD_FILE" ] &&
      [ ! -s "$HOME_DIR/secrets/synapse/smtp_password" ]; then
      die "有 --smtp-user 时要用 --smtp-password-file 给出密码" 2
    fi
  elif [ -n "${ARG[--smtp-user]:-}${ARG[--mail-from]:-}$SMTP_PASSWORD_FILE" ]; then
    die "邮件的其他选项要和 --smtp-host 一起给" 2
  fi
  if [ -n "$SMTP_PASSWORD_FILE" ] && [ ! -s "$SMTP_PASSWORD_FILE" ]; then
    die "读不到 --smtp-password-file：$SMTP_PASSWORD_FILE" 2
  fi
}

# ---- The machine ----------------------------------------------------------------

check_machine() {
  [ "$(id -u)" = 0 ] || die "要用 root 运行：sudo bash install.sh ..." 2
  OS_ID="" OS_VERSION="" OS_CODENAME=""
  if [ -r /etc/os-release ]; then
    # shellcheck disable=SC1091 # the system's own file
    OS_ID=$(. /etc/os-release && echo "${ID:-}")
    # shellcheck disable=SC1091
    OS_VERSION=$(. /etc/os-release && echo "${VERSION_ID:-}")
    # shellcheck disable=SC1091
    OS_CODENAME=$(. /etc/os-release && echo "${UBUNTU_CODENAME:-${VERSION_CODENAME:-}}")
  fi
  case "$OS_ID $OS_VERSION" in
    "debian 12" | "debian 13" | "ubuntu 22.04" | "ubuntu 24.04") ;;
    *) warn "只在 Debian 12、13 和 Ubuntu 22.04、24.04 上测过，这台是 ${OS_ID:-未知} ${OS_VERSION}" ;;
  esac
  local tool
  for tool in curl tar ip getent base64 od sed awk; do
    command -v "$tool" >/dev/null || die "缺少命令 $tool"
  done
  local memory_mb
  memory_mb=$(awk '/^MemTotal:/ {print int($2 / 1024)}' /proc/meminfo)
  [ "$memory_mb" -ge 1800 ] || warn "内存只有 ${memory_mb} MB，建议至少 2 GB"
  local parent free_mb
  parent=$HOME_DIR
  while [ ! -d "$parent" ]; do parent=$(dirname "$parent"); done
  free_mb=$(df -Pm "$parent" | awk 'NR == 2 {print $4}')
  [ "$free_mb" -ge 10000 ] || warn "$parent 所在的磁盘只剩 ${free_mb} MB，建议至少 10 GB"
  if command -v timedatectl >/dev/null &&
    [ "$(timedatectl show -p NTPSynchronized --value 2>/dev/null || true)" = no ]; then
    warn "系统时间没有自动校准。中继的凭据按时间过期，请打开时间同步（timedatectl set-ntp true）"
  fi
}

ensure_docker() {
  if ! command -v docker >/dev/null; then
    case $OS_ID in
      debian | ubuntu) ;;
      *) die "这个系统上不能自动安装 Docker。先装好 Docker 和它的 compose 插件，再运行本脚本" ;;
    esac
    [ -n "$OS_CODENAME" ] || die "看不出系统的版本代号，不能自动安装 Docker"
    say "从 Docker 的软件源安装 Docker"
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq ca-certificates curl >/dev/null
    install -m 0755 -d /etc/apt/keyrings
    curl -fsSL "https://download.docker.com/linux/$OS_ID/gpg" -o /etc/apt/keyrings/docker.asc
    chmod a+r /etc/apt/keyrings/docker.asc
    cat >/etc/apt/sources.list.d/docker.sources <<EOF
Types: deb
URIs: https://download.docker.com/linux/$OS_ID
Suites: $OS_CODENAME
Components: stable
Architectures: $(dpkg --print-architecture)
Signed-By: /etc/apt/keyrings/docker.asc
EOF
    apt-get update -qq
    apt-get install -y -qq docker-ce docker-ce-cli containerd.io docker-buildx-plugin \
      docker-compose-plugin >/dev/null
    if [ -d /run/systemd/system ]; then
      systemctl enable --now docker >/dev/null
    fi
  fi
  docker compose version >/dev/null 2>&1 || die "缺少 Docker 的 compose 插件（docker-compose-plugin）"
  docker info >/dev/null 2>&1 || die "Docker 没有运行：systemctl start docker"
}

local_ipv4s() {
  ip -4 -o addr show 2>/dev/null | awk '{split($4, a, "/"); print a[1]}'
}

dns_ipv4s() {
  getent ahostsv4 "$DOMAIN" 2>/dev/null | awk '{print $1}' | sort -u || true
}

dns_ipv6s() {
  getent ahostsv6 "$DOMAIN" 2>/dev/null | awk '$1 !~ /^::ffff:/ {print $1}' | sort -u || true
}

# PUBLIC_IP: where clients reach the relay. RELAY_IP: the address of this host
# that traffic to it arrives at; it differs behind 1:1 NAT, as on many clouds,
# and then coturn must be told the public one (external-ip).
find_addresses() {
  local resolved
  resolved=$(dns_ipv4s)
  if [ -z "$PUBLIC_IP" ]; then
    PUBLIC_IP=$(printf '%s\n' "$resolved" | head -n 1)
  fi
  if [ -z "$PUBLIC_IP" ]; then
    if [ "$TLS" = acme ]; then
      die "域名 $DOMAIN 还没有 A 记录。先把它解析到这台服务器的公网 IPv4 地址（见 README.md），等几分钟再运行"
    fi
    PUBLIC_IP=$(ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p')
    PUBLIC_IP=${PUBLIC_IP:-127.0.0.1}
  fi
  if [ -n "$resolved" ] && ! grep -qx "$PUBLIC_IP" <<<"$resolved"; then
    warn "域名 $DOMAIN 的 A 记录是 $(echo "$resolved" | tr '\n' ' ')，不是 $PUBLIC_IP"
  fi
  if [ "$TLS" = acme ]; then
    local address local_all
    local_all=$(ip -6 -o addr show scope global 2>/dev/null | awk '{split($4, a, "/"); print a[1]}')
    for address in $(dns_ipv6s); do
      grep -qx "$address" <<<"$local_all" ||
        warn "域名 $DOMAIN 的 AAAA 记录 $address 不在这台服务器上。用 IPv6 的手机会连不上，请改正或删掉这条记录"
    done
  fi
  NAT=0
  if [[ $PUBLIC_IP == 127.* ]] || grep -qx "$PUBLIC_IP" <<<"$(local_ipv4s)"; then
    RELAY_IP=$PUBLIC_IP
  else
    RELAY_IP=$(ip -4 route get "$PUBLIC_IP" 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p')
    [ -n "$RELAY_IP" ] || die "找不到这台服务器对外的网卡地址"
    NAT=1
    say "公网地址 $PUBLIC_IP 不在本机的网卡上（1:1 NAT），中继按 $PUBLIC_IP 对外，在 $RELAY_IP 上接收"
  fi
}

port_taken() {
  local protocol=$1 port=$2
  grep -Eq "[:.]$port\$" <<<"$(ss -Hln "--$protocol" 2>/dev/null | awk '{print $4}')"
}

# The compose project is always "usir": one server per machine.
check_other_install() {
  local dirs
  dirs=$(docker ps -a --filter label=com.docker.compose.project=usir \
    --format '{{.Label "com.docker.compose.project.working_dir"}}' | sort -u)
  if [ -n "$dirs" ] && [ "$dirs" != "$HOME_DIR" ]; then
    die "这台机器上已经在 $(echo "$dirs" | tr '\n' ' ')装了 U社 服务器。一台机器只能装一台；要升级它，用 --home 给出那个目录"
  fi
}

check_ports() {
  if [ -n "$(docker ps -q --filter label=com.docker.compose.project=usir)" ]; then
    return 0 # our own containers hold them
  fi
  if ! command -v ss >/dev/null; then
    warn "没有 ss 命令，跳过端口检查"
    return 0
  fi
  local port taken=""
  for port in $TCP_PORTS; do
    if port_taken tcp "$port"; then taken+=" TCP $port"; fi
  done
  for port in $UDP_PORTS; do
    if port_taken udp "$port"; then taken+=" UDP $port"; fi
  done
  [ -z "$taken" ] || die "这些端口已经被别的程序占用：$taken。U社 服务器要独占它们"
}

# ---- Files under HOME_DIR ---------------------------------------------------------

prepare_home() {
  install -d -m 0755 "$HOME_DIR" "$HOME_DIR/config" "$HOME_DIR/bin" "$HOME_DIR/data"
  install -d -m 0700 "$HOME_DIR/secrets" "$HOME_DIR/data/caddy" "$HOME_DIR/data/caddy-config"
  install -d -m 0700 -o "$SYNAPSE_UID" -g "$SYNAPSE_UID" "$HOME_DIR/secrets/synapse" "$HOME_DIR/data/synapse"
  install -d -m 0700 -o "$POSTGRES_UID" -g "$POSTGRES_UID" "$HOME_DIR/data/postgres"
}

new_base64_key() { head -c 32 /dev/urandom | base64 -w0 && echo; }
new_token() { head -c 32 /dev/urandom | base64 -w0 | tr '+/' '-_' | tr -d '=' && echo; }
new_hex() { head -c 32 /dev/urandom | od -An -v -tx1 | tr -d ' \n' && echo; }

# ensure_secret FILE GENERATOR UID GID [DATA_DIR]: make FILE once, never again.
# With DATA_DIR, a missing FILE next to existing data is an error: the data
# cannot be used with a new secret.
ensure_secret() {
  local file=$1 generator=$2 uid=$3 gid=$4 data=${5:-}
  if [ ! -s "$file" ]; then
    if [ -n "$data" ] && [ -n "$(ls -A "$data" 2>/dev/null)" ]; then
      die "$file 不见了，但 $data 里已经有数据。请从备份里恢复这个文件再运行：换一个新的，已有的数据就用不了"
    fi
    (umask 077 && "$generator" >"$file.new" && mv "$file.new" "$file")
  fi
  chown "$uid:$gid" "$file"
  chmod 0400 "$file"
}

ensure_secrets() {
  local s=$HOME_DIR/secrets synapse=$HOME_DIR/secrets/synapse u=$SYNAPSE_UID
  ensure_secret "$s/postgres_password" new_hex "$POSTGRES_UID" "$POSTGRES_UID" "$HOME_DIR/data/postgres"
  # Email addresses and phone numbers are kept only as hashes keyed with it.
  ensure_secret "$synapse/identity_key" new_base64_key "$u" "$u" "$HOME_DIR/data/synapse"
  ensure_secret "$synapse/admin_link_key" new_base64_key "$u" "$u"
  # The content a report was checked against is sealed with this key (WP10's
  # governance): with another key the earlier reports cannot be opened. Servers
  # installed before it existed get one now; once made (USIR_EVIDENCE_KEY in
  # .env), losing it is an error, like the identity key.
  if [ "$(stored USIR_EVIDENCE_KEY)" = 1 ] && [ ! -s "$synapse/evidence_key" ]; then
    die "$synapse/evidence_key 不见了。请从备份里恢复它再运行：换一个新的，以前的举报内容就打不开了。确实找不回来时，从 $HOME_DIR/.env 删掉 USIR_EVIDENCE_KEY 这一行再运行，会生成一个新的"
  fi
  ensure_secret "$synapse/evidence_key" new_base64_key "$u" "$u"
  ensure_secret "$synapse/turn_secret" new_token "$u" "$u"
  # The daily traffic cap (ADR 0011): coturn's password for its statistics, and
  # the module's passwords for the statistics and for coturn's command line.
  # Servers installed before the cap existed get them now.
  ensure_secret "$s/turn_stats_coturn_password" new_token 0 0
  ensure_secret "$synapse/turn_stats_password" new_token "$u" "$u"
  ensure_secret "$synapse/turn_cli_password" new_token "$u" "$u"
  ensure_secret "$synapse/macaroon_secret_key" new_token "$u" "$u"
  ensure_secret "$synapse/form_secret" new_token "$u" "$u"
  # libpq's password file: Synapse's config names it instead of the password.
  (umask 077 && printf '127.0.0.1:5432:synapse:synapse:%s\n' "$(cat "$s/postgres_password")" >"$synapse/pgpass.new")
  chown "$u:$u" "$synapse/pgpass.new"
  chmod 0400 "$synapse/pgpass.new"
  mv "$synapse/pgpass.new" "$synapse/pgpass"
  if [ -n "$SMTP_PASSWORD_FILE" ]; then
    (umask 077 && head -n 1 "$SMTP_PASSWORD_FILE" >"$synapse/smtp_password.new")
    chown "$u:$u" "$synapse/smtp_password.new"
    chmod 0400 "$synapse/smtp_password.new"
    mv "$synapse/smtp_password.new" "$synapse/smtp_password"
  fi
  if [ -z "$SMTP_USER" ]; then
    rm -f "$synapse/smtp_password"
  fi
}

copy_files() {
  install -m 0644 "$here/compose.yaml" "$HOME_DIR/compose.yaml"
  install -m 0644 "$root/server/deploy/dev/synapse/baseline.yaml" "$HOME_DIR/config/baseline.yaml"
  install -m 0644 "$here/synapse/production.yaml" "$HOME_DIR/config/production.yaml"
  install -m 0644 "$here/synapse/log.config" "$HOME_DIR/config/log.config"
  install -m 0644 "$here/ingress/Caddyfile" "$HOME_DIR/config/Caddyfile"
  install -m 0644 "$here/postgres/pg_hba.conf" "$HOME_DIR/config/pg_hba.conf"
  install -m 0755 "$here/selfcheck.sh" "$HOME_DIR/bin/selfcheck"
  install -m 0644 "$here/selfcheck.py" "$HOME_DIR/bin/selfcheck.py"
}

write_server_yaml() {
  local email="" file=$HOME_DIR/config/server.yaml
  if [ -n "$SMTP_HOST" ]; then
    email="
        # Verification codes by email, through $SMTP_HOST.
        email:
          smtp_host: \"$SMTP_HOST\"
          smtp_port: $SMTP_PORT
          smtp_security: $SMTP_SECURITY
          from: \"$MAIL_FROM\""
    if [ -n "$SMTP_USER" ]; then
      email+="
          smtp_user: \"$SMTP_USER\"
          smtp_password_path: /run/usir/smtp_password"
    fi
  fi
  cat >"$file.new" <<EOF
# SPDX-License-Identifier: AGPL-3.0-only
#
# The settings of this server, loaded by Synapse after baseline.yaml and
# production.yaml. install.sh writes this file again on every run: change the
# options of install.sh (kept in ../.env), not this file. It holds no secret;
# those are files under /run/usir, which is <home>/secrets/synapse.

server_name: "$DOMAIN"
public_baseurl: "https://$DOMAIN/"
signing_key_path: "/data/$DOMAIN.signing.key"
macaroon_secret_key_path: /run/usir/macaroon_secret_key
form_secret_path: /run/usir/form_secret

database:
  name: psycopg2
  args:
    user: synapse
    database: synapse
    host: 127.0.0.1
    port: 5432
    passfile: /run/usir/pgpass
    cp_min: 5
    cp_max: 10

modules:
  - module: usir_synapse.UsirModule
    config:
      # The module calls Synapse's admin API on the local listener.
      admin_api_base_url: http://127.0.0.1:8008
      # Rate limits by client address: the ingress proxy on this host sends the
      # address in this header on /_usir/client/v1/auth/ and /_usir/public/ only.
      client_address_header: X-Usir-Client-Address
      trusted_proxies: ["127.0.0.1"]
      tunables:
        # A self-hosted server is not open for registration: the operator hands
        # out invite codes (usir-admin invite create). It can be switched at any
        # time: usir-admin config set auth.invite_code_required=false
        auth.invite_code_required: true
      auth:
        identity_key_path: /run/usir/identity_key
        admin_link_key_path: /run/usir/admin_link_key$email
      # Temporary credentials for this server's coturn (shared secret), and each
      # account's daily traffic cap: coturn's reports come through its
      # statistics, sessions over the cap end through its command line
      # (usir-admin config set relay.daily_mib=<MiB>).
      relay:
        turn_shared_secret_path: /run/usir/turn_secret
        uris:
          - "turn:$DOMAIN:3478?transport=udp"
          - "turn:$DOMAIN:3478?transport=tcp"
        traffic:
          stats: {port: 6390, password_path: /run/usir/turn_stats_password}
          cli: {port: 5766, password_path: /run/usir/turn_cli_password}
      # The pages of the backend at https://$DOMAIN/admin/, built into the image.
      # Log in with a link from usir-admin link --name <who>.
      governance:
        admin_ui_dir: /usr/local/share/usir/admin
        # Seals the content of checked reports, which the backend opens.
        evidence_key_path: /run/usir/evidence_key
EOF
  mv "$file.new" "$file"
}

write_turn_config() {
  local file=$HOME_DIR/secrets/turnserver.conf
  {
    cat "$here/coturn/turnserver.conf"
    echo
    echo "# ---- This server (install.sh) ----"
    echo "realm=$DOMAIN"
    echo "static-auth-secret=$(cat "$HOME_DIR/secrets/synapse/turn_secret")"
    echo "cli-password=$(cat "$HOME_DIR/secrets/synapse/turn_cli_password")"
    printf 'redis-statsdb="ip=127.0.0.1 port=6390 user=coturn password=%s dbname=0 connect_timeout=30"\n' \
      "$(cat "$HOME_DIR/secrets/turn_stats_coturn_password")"
    if [ "$NAT" = 1 ]; then
      echo "external-ip=$PUBLIC_IP/$RELAY_IP"
    fi
  } >"$file.new"
  chown "0:$COTURN_GID" "$file.new"
  chmod 0440 "$file.new"
  mv "$file.new" "$file"
}

# The relay's statistics: the template, then the two users with the SHA-256 of
# their passwords (the passwords themselves stay with coturn and the module).
write_stats_config() {
  local file=$HOME_DIR/secrets/turn-stats.conf s=$HOME_DIR/secrets
  local coturn usir
  coturn=$(tr -d '\n' <"$s/turn_stats_coturn_password" | sha256sum | cut -d' ' -f1)
  usir=$(tr -d '\n' <"$s/synapse/turn_stats_password" | sha256sum | cut -d' ' -f1)
  {
    cat "$here/coturn/stats.conf"
    echo
    echo "# ---- This server (install.sh) ----"
    echo "user coturn on #$coturn resetchannels &$TRAFFIC_PATTERN resetkeys -@all +publish +select +ping +auth"
    echo "user usir on #$usir resetchannels &$TRAFFIC_PATTERN resetkeys -@all +psubscribe +punsubscribe +ping +auth"
  } >"$file.new"
  chown "$VALKEY_UID:$VALKEY_UID" "$file.new"
  chmod 0400 "$file.new"
  mv "$file.new" "$file"
}

write_env() {
  local file=$HOME_DIR/.env
  {
    echo "# Written by install.sh on every run and read again by the next one;"
    echo "# docker compose reads it too. No secret is in here."
    printf "USIR_DOMAIN='%s'\n" "$DOMAIN"
    printf "USIR_TLS='%s'\n" "$TLS"
    printf "USIR_PUBLIC_IP='%s'\n" "$PUBLIC_IP"
    printf "USIR_RELAY_IP='%s'\n" "$RELAY_IP"
    printf "USIR_SYNAPSE_IMAGE='%s'\n" "$IMAGE"
    printf "USIR_REVISION='%s'\n" "$REVISION"
    printf "USIR_SMTP_HOST='%s'\n" "$SMTP_HOST"
    printf "USIR_SMTP_PORT='%s'\n" "$SMTP_PORT"
    printf "USIR_SMTP_SECURITY='%s'\n" "$SMTP_SECURITY"
    printf "USIR_SMTP_USER='%s'\n" "$SMTP_USER"
    printf "USIR_MAIL_FROM='%s'\n" "$MAIL_FROM"
    echo "USIR_EVIDENCE_KEY='1'"
  } >"$file.new"
  chmod 0644 "$file.new"
  mv "$file.new" "$file"
}

write_admin_command() {
  local file=$HOME_DIR/bin/usir-admin
  cat >"$file.new" <<EOF
#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Written by U社 install.sh: the back end of the server in $HOME_DIR on the
# command line (usir-admin --help), run inside its Synapse container.
exec docker compose --project-directory '$HOME_DIR' -f '$HOME_DIR/compose.yaml' \\
  exec -T -u $SYNAPSE_UID:$SYNAPSE_UID synapse \\
  usir-admin -c /config/baseline.yaml -c /config/production.yaml -c /config/server.yaml "\$@"
EOF
  chmod 0755 "$file.new"
  mv "$file.new" "$file"
  ln -sfn "$file" /usr/local/bin/usir-admin
}

# ---- Image, start, checks ---------------------------------------------------------

source_revision() {
  if [ -n "${USIR_SOURCE_REVISION:-}" ]; then
    echo "$USIR_SOURCE_REVISION"
    return
  fi
  local git=(git -c "safe.directory=$root" -C "$root") revision
  if command -v git >/dev/null && "${git[@]}" rev-parse --git-dir >/dev/null 2>&1; then
    revision=$("${git[@]}" rev-parse HEAD)
    if [ -n "$("${git[@]}" status --porcelain -- server/deploy server/synapse-modules/usir_synapse web/admin web/shared)" ]; then
      revision+=-modified
    fi
    echo "$revision"
    return
  fi
  echo unknown
}

# The pages of the backend: web/admin/Dockerfile builds them with Node from the
# npm lockfile into /dist of a small image, whose files are copied to $1. The
# image is removed again; Docker's build cache keeps the next build short.
# Behind a proxy that re-terminates TLS, USIR_BUILD_CA names the proxy's CA
# bundle: the build then runs on the host's network with this shell's proxy
# settings, and npm trusts the bundle (the build secret build_ca, which stays
# out of the image).
build_admin_ui() {
  local dest=$1 image=usir-admin-ui:build-$$ container name
  local -a options=(--quiet -f "$root/web/admin/Dockerfile" -t "$image")
  if [ -n "${USIR_BUILD_CA:-}" ]; then
    [ -f "$USIR_BUILD_CA" ] || die "USIR_BUILD_CA 指的文件不存在：$USIR_BUILD_CA"
    options+=(--network host --secret "id=build_ca,src=$USIR_BUILD_CA")
    for name in HTTPS_PROXY https_proxy NO_PROXY no_proxy; do
      if [ -n "${!name:-}" ]; then
        options+=(--build-arg "$name=${!name}")
      fi
    done
  fi
  say "构建后台的网页"
  docker build "${options[@]}" "$root/web" >/dev/null || die "后台网页的构建失败"
  container=$(docker create "$image") || die "后台网页的镜像打不开"
  if ! docker cp "$container:/dist" "$dest" >/dev/null; then
    docker rm "$container" >/dev/null || true
    die "后台网页的文件取不出来"
  fi
  docker rm "$container" >/dev/null
  docker image rm "$image" >/dev/null
}

build_image() {
  REVISION=$(source_revision)
  case $REVISION in
    unknown) IMAGE=usir-synapse:local-$(date +%s) ;;
    *-modified) IMAGE=usir-synapse:${REVISION:0:12}-modified-$(date +%s) ;;
    *) IMAGE=usir-synapse:${REVISION:0:12} ;;
  esac
  say "构建 Synapse 镜像 $IMAGE"
  local context
  context=$(mktemp -d)
  cp "$here/synapse/Dockerfile" "$context/Dockerfile"
  tar -C "$root/server/synapse-modules" --exclude=__pycache__ --exclude='*.pyc' -cf - usir_synapse |
    tar -C "$context" -xf -
  build_admin_ui "$context/admin-ui"
  if ! docker build --quiet --build-arg "USIR_REVISION=$REVISION" -t "$IMAGE" "$context" >/dev/null; then
    rm -rf "$context"
    die "Synapse 镜像构建失败"
  fi
  rm -rf "$context"
}

compose() {
  docker compose --project-directory "$HOME_DIR" -f "$HOME_DIR/compose.yaml" "$@"
}

start() {
  say "启动服务器（数据库、Synapse、入口代理、中继和它的统计）"
  if ! compose up -d --force-recreate --remove-orphans --wait --wait-timeout 300; then
    compose ps || true
    die "有容器没有正常启动。看日志：cd $HOME_DIR && docker compose logs synapse（或者 db、ingress、turn、turn-stats）"
  fi
}

remove_old_images() {
  local image
  docker image ls --format '{{.Repository}}:{{.Tag}}' usir-synapse | while read -r image; do
    if [ "$image" != "$IMAGE" ]; then
      docker image rm "$image" >/dev/null 2>&1 || true
    fi
  done
}

selfcheck() {
  say "自检"
  "$HOME_DIR/bin/selfcheck"
}

FIRST_INVITES=""

issue_first_invites() {
  local marker=$HOME_DIR/.first-invites-issued
  [ ! -e "$marker" ] || return 0
  if [ "$INVITES" -gt 0 ]; then
    FIRST_INVITES=$("$HOME_DIR/bin/usir-admin" invite create --count "$INVITES" --max-uses 1 \
      --days "$INVITE_DAYS" --name install) || die "邀请码没有发出来：usir-admin invite create --help"
  fi
  touch "$marker"
}

summary() {
  echo
  echo "U社 服务器装好了：https://$DOMAIN"
  if [ "$TLS" = internal ]; then
    echo "  证书：Caddy 自签的测试证书。其他服务器和 App 不认它，只能用来测试"
  else
    echo "  证书：Let's Encrypt，自动续期"
  fi
  echo "  中继：$PUBLIC_IP 的 3478 端口（UDP 和 TCP），转发用 UDP 49152-49999"
  echo "  中继的流量：每个账号每天 2 GiB，超过后当天不能再用。改：usir-admin config set relay.daily_mib=<MiB>"
  if [ -n "$SMTP_HOST" ]; then
    echo "  邮箱验证码：经 $SMTP_HOST 发送"
  else
    echo "  邮箱验证码：没有设置邮件服务器，不开放邮箱注册（--smtp-host 可以加上）"
  fi
  echo "  注册要邀请码。关掉：usir-admin config set auth.invite_code_required=false"
  if [ -n "$FIRST_INVITES" ]; then
    echo
    echo "第一批邀请码，每个能用 1 次，$INVITE_DAYS 天内有效。只显示这一次："
    local code
    while read -r code; do
      printf '  %s\n' "$code"
    done <<<"$FIRST_INVITES"
  fi
  echo
  echo "后台：https://$DOMAIN/admin/。登录链接用 usir-admin link --name <你的名字> 签发，一次有效"
  echo "管理：usir-admin invite create | list | revoke，usir-admin config get | set（usir-admin --help）"
  echo "自检：$HOME_DIR/bin/selfcheck。升级：用新版本的 install.sh 再运行一次"
  echo "备份：$HOME_DIR/secrets 和 $HOME_DIR/data 要一起备份。secrets/synapse/identity_key"
  echo "  丢了，用邮箱和手机号注册的账号就再也登录不了；evidence_key 丢了，举报的内容就打不开"
  echo "防火墙要放行：TCP 80、443，UDP 和 TCP 3478，UDP 49152-49999"
}

main() {
  parse_args "$@"
  if [ "$CHECK_ONLY" = 1 ]; then
    [ -x "$HOME_DIR/bin/selfcheck" ] || die "$HOME_DIR 里没有装好的服务器"
    # Not exec: the trap must still remove a downloaded source.
    "$HOME_DIR/bin/selfcheck"
    return
  fi
  load_settings
  check_machine
  ensure_docker
  check_other_install
  find_addresses
  check_ports
  prepare_home
  ensure_secrets
  copy_files
  build_image
  write_server_yaml
  write_turn_config
  write_stats_config
  write_env
  write_admin_command
  start
  remove_old_images
  local status=0
  selfcheck || status=$?
  if [ "$status" != 0 ]; then
    # shellcheck disable=SC1111 # Chinese quotation marks in the text
    die "自检没有全部通过，见上面的“没通过”。改好后再运行一次 install.sh，或者只运行 $HOME_DIR/bin/selfcheck"
  fi
  issue_first_invites
  summary
}

main "$@"
