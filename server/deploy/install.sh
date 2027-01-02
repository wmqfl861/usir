#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# One-click install of a U社 server on a fresh Debian 12/13 or Ubuntu
# 22.04/24.04/26.04 machine, and its upgrade: `usir-admin upgrade` runs the copy of it
# that the installation keeps, <home>/bin/upgrade (with no options it keeps
# those of the last run). When the version changes it first makes a backup
# (backup.sh) into <home>/backups/before-upgrade. With --restore it puts a
# server back from such a backup, on a new machine or into an empty --home.
# README.md next to this file says what the server needs (DNS records, open
# ports) and what gets installed.
#
#   curl -fsSLO https://raw.githubusercontent.com/wmqfl861/usir/main/server/deploy/install.sh
#   sudo bash install.sh --domain hs1.example.org
#   sudo bash install.sh --restore usir-backup-….tar.age --backup-key backup_key
#   sudo usir-admin upgrade
#
# Outside a checkout of the repository it downloads the newest signed release,
# checks it and runs the install.sh in there (ADR 0022; while the project has no
# release keys: main, and with --ref any commit, unsigned). It writes
# everything under --home (default /opt/usir), installs Docker from Docker's own
# apt repository when Docker is missing, age (which encrypts the backups) from
# the system's, and links /usr/local/bin/usir-admin. Secrets are generated
# here, kept in files under <home>/secrets and never printed. Printed once, at
# the end of the first install: a login link for the backend and the first invite
# codes.

set -euo pipefail
umask 022
# Whatever language the machine is set to: in Turkish [a-z] has no "i" and the small letter
# of I is another one, in Latvian [a-z] has no "y".
export LC_ALL=C.UTF-8

REPOSITORY=wmqfl861/usir
DEFAULT_REF=main
DEFAULT_HOME=/opt/usir
DEFAULT_INVITES=5
INVITE_DAYS=30
LINK_MINUTES=15
# The number of the newest release, which a server compares with its own once a
# day (docs/adr/0019-newer-versions.md): the file on the default branch.
RELEASE_FILE=server/synapse-modules/usir_synapse/release.json
# How long to wait for another program that is installing packages.
APT_WAIT_S=900
# Fixed by the images: Synapse's user, postgres in postgres:*-alpine, nogroup
# in the coturn image, valkey in the valkey image.
SYNAPSE_UID=991
POSTGRES_UID=70
COTURN_GID=65534
VALKEY_UID=999
# Ours: the user compose.yaml runs the push gateway as.
PUSH_UID=992
# Ports on the host: the ingress proxy (80, and 443 together with the relay), the
# relay (3478) and, on 127.0.0.1, Caddy's health check, PostgreSQL, Synapse, the
# relay's statistics (6390) and the relay's command line (5766).
TCP_PORTS="80 443 3478 2080 5432 8008 6390 5766"
UDP_PORTS="3478"
# And the push gateway's and the community directory's, on 127.0.0.1, where there is one.
PUSH_PORT=5000
DIRECTORY_PORT=8090
# coturn's traffic reports, the one channel pattern both users of the relay's
# statistics may use (usir_synapse.relay.traffic.TRAFFIC_PATTERN).
TRAFFIC_PATTERN='turn/realm/*/user/*/allocation/*/traffic'
# The app whose pushes the gateway takes (contracts/constants.yaml, app_id).
DEFAULT_PUSH_APP_ID=org.usir.app
# The push services it sends to for UnifiedPush: the public ones of the
# distributors Sunup (Mozilla), gCompat-UP (Google), ntfy and Conversations.
DEFAULT_PUSH_ENDPOINTS=updates.push.services.mozilla.com,fcm.googleapis.com,ntfy.sh,up.conversations.im

usage() {
  cat <<'EOF'
用法：sudo bash install.sh --domain <服务器名> [选项]
      sudo bash install.sh --restore <备份> --backup-key <密钥> [--home DIR] [选项]
      sudo usir-admin upgrade [选项]

第一次安装要给 --domain。装好以后，升级和改选项都用 usir-admin upgrade，不用再下载 install.sh；
没有给的选项沿用上次的设置。

  --domain NAME           服务器名，也是网址和中继的地址，比如 hs1.example.org。装好后不能再改
  --tls acme|internal     acme（默认）：向 Let's Encrypt 申请证书。internal：Caddy 自签，只用于测试
  --public-ip ADDR        中继对外的 IPv4 地址。默认取域名的 A 记录
  --home DIR              安装目录，默认 /opt/usir。usir-admin upgrade 记得它，不用再给
  --invites N             第一次安装时发放的邀请码个数，默认 5，每个能用 1 次，30 天内有效
  --smtp-host HOST        发邮箱验证码用的 SMTP 服务器。不给就不开放邮箱注册
  --smtp-port PORT        默认按 --smtp-security：starttls 587，tls 465
  --smtp-security MODE    starttls（默认）或 tls。不加密的发信不支持
  --smtp-user USER        SMTP 的用户名
  --smtp-password-file F  存着 SMTP 密码的文件。密码不要写在命令行上
  --mail-from ADDR        发件人，比如 "U社 <codes@example.org>"
  --no-smtp               去掉以前设置的邮件服务器
  --operator-email EMAIL  缺安全更新、有新的举报时，服务器给这个地址发邮件，举报的信只写有几条，每天最多一封，
                          “伤害未成年人”的不等到第二天。磁盘快满、几天没有备份、证书没有续上，
                          或者短信验证码发不出去时也发。装完先寄一封试试，结尾写明怎样了。
                          要有 --smtp-host；给空的值（""）就去掉
  --backup-daily HH:MM    每天这个钟点自动备份一次，写到 <安装目录>/backups，比如 03:30，按这台机器的时区。
                          给空的值（""）就关掉，默认关
  --backup-keep N         自动备份留最新的几个，默认 7
  --backup-copy-url URL   写到 <安装目录>/backups 的备份做好以后，再存一份到这个云存储的桶：桶在 S3 接口上的地址，
                          比如 https://my-backups.s3.eu-central-1.amazonaws.com（README.md 的“存到云存储”）。
                          给空的值（""）就不存了。下面两个要一起给
  --backup-copy-key-id ID 云存储给的密钥的 ID，也叫 Access Key ID
  --backup-copy-secret-file F  存着这把密钥（Secret Access Key）的文件。密钥不要写在命令行上
  --backup-copy-keep N    那里留最新的几个，默认和本机一样
  --backup-copy-region R  那里的区域。多半写在地址里，自检说不对时才要给
  --update-check yes|no   每天从 GitHub 读一次最新版本的编号，有新版本就在自检和网页后台里提示，默认 yes。
                          不发送这台服务器的任何信息，也不自动升级
  --delayed-events DUR    打开 Synapse 的定时发送（MSC4140），最长 DUR，比如 2d（数字后面可带 s/m/h/d/w/y）。
                          只给跑“推送到达”测量的测试服务器用，正式服务器不用；给空的值（""）就关掉，默认关
  --directory-url URL     社群目录的地址。没有目录，就不能在 App 里搜索社群、把社群上架。默认用 U社 官方的，
                          它随 U社 正式上线，在那以前默认没有；给空的值（""）就不用目录
  --admin-from LIST       网页后台只让这些地址打开，别的地址看不到它：IP 地址或者网段，用逗号分开，比如
                          203.0.113.7,2001:db8:1::/48。默认不限制；给空的值（""）就去掉
  --from DIR|URL          从本机目录或网址取签名的清单和代码包，而不是 GitHub；签名照样核对。连不上
                          GitHub 的机器，在别处下载好拷过去就能装
  --ref REF               装没有签名的某一版：分支、标签或提交，会警告，只给开发和测试用。这两个选项
                          在仓库里运行时不能用，那时装的就是仓库里的源码
  --no-backup             升级时不先备份。默认版本变了就先备份到 <安装目录>/backups/before-upgrade，
                          留最新的 2 个，满 29 天的由以后的备份删掉
  --restore FILE          从 backup 做的备份恢复服务器：在一台新机器上，或者一个空的 --home 里
  --backup-key KEYFILE    --restore 用的密钥，就是原来那台服务器的 secrets/backup_key
  --logout-all            和 --restore 一起用：恢复后所有设备都要重新登录。备份之后有设备因为丢了、被盗而
                          下线时用，否则它又能登录。装好的服务器用 <安装目录>/bin/logout-all
  --new-secrets           换掉这台服务器能换的密钥，包括签名密钥、证书和备份的密钥：备份连同它的密钥落到
                          别人手里，或者有人进过服务器时用（README.md 的“数据库或备份落到别人手里”）
  --check                 不安装，只对装好的服务器做一遍自检
  -h, --help              显示这段说明

官方服务器，以及自己构建 App 的人用的（README.md 的“官方服务器”）：

  --google-client-ids IDS App 和官网在 Google 的客户端 ID，用逗号分开。给了就开放用 Google 账号注册。写 app 就是
                          官方的 App 里写好的那一个：用户用它的自建服务器，不用自己去 Google 登记
  --apple-client-ids IDS  App 的 bundle ID 和官网的 Services ID，用逗号分开。给了就开放用 Apple 账号注册。写 app
                          也一样
  --sms-url URL           发短信验证码用的短信网关的地址。给了就开放手机号注册
  --sms-token-file F      存着短信网关令牌的文件。令牌不要写在命令行上
  --sms-signature NAME    短信开头【】里的签名，默认 U社
  --directory-domain NAME 社群目录的域名，比如 directory.example.org，也要解析到这台服务器。给了就在这台服务器
                          上装目录，由它的后台管理，不用再给 --directory-url
  --directory-admin yes|no  目录不在这台服务器上时，这里的后台也管理 --directory-url 的目录，默认 no
  --site-domain NAME      官网的域名，比如 www.example.org，也要解析到这台服务器；和服务器名同一个也行。
                          给了就在这台服务器上装官网
  --site-google-client-id ID  官网的注销账号页用的 Google 客户端 ID，--google-client-ids 里的一个
  --site-apple-client-id ID   官网的注销账号页用的 Services ID，--apple-client-ids 里的一个
  --push-domain NAME      推送网关的域名，比如 push.example.org，也要解析到这台服务器。给了就装推送网关
  --push-app-id ID        推送网关给哪个 App 推送，默认 org.usir.app
  --push-apns-key-file F  苹果推送的密钥：开发者账号里下载的 .p8 文件。下面两个要一起给
  --push-apns-key-id ID   这个密钥的 Key ID，10 个字符
  --push-apns-team-id ID  开发者账号的 Team ID，10 个字符
  --push-endpoints LIST   UnifiedPush 只往这些推送服务发：主机名，用逗号分开，*.example.org 是它的子域名。
                          默认是几家公开的，给空的值就用默认的
  --push-contact EMAIL    推送服务找推送网关的运营者用的邮箱，默认 postmaster@<服务器名>

--directory-url、--directory-domain、--google-client-ids、--apple-client-ids、--sms-url、--push-domain、
推送的两个密钥文件和官网的三个选项，给空的值（""）就去掉以前设置的。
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

# ---- Verifying a signed release manifest (ADR 0022) ----------------------------
# One line of canonical JSON, newline-terminated, "sig" last, Ed25519 over the rest
# (the "ctx" field is the purpose); contracts/formats/server-release.md. The module
# does the same with PyNaCl (usir_synapse/auth/server_release.py); both keep to the
# vectors in contracts/testvectors/server-release/. openssl, not python3, which a
# minimal install may lack (ADR 0022, item 6).

# The release public keys this build trusts (the project's two, base64url, 32 bytes
# each). Empty until the project has made them; while empty install.sh installs main
# (ADR 0022, item 11). One line on purpose: a test checks it against constants.yaml.
RELEASE_KEYS=()

RELEASE_CTX='usir:server-release:v1'
RELEASE_KEYS_CTX='usir:server-release-keys:v1'

# Set by verify_manifest to the manifest's own fields: its signed text with the next_keys
# changes taken out, so release/security/commit/archive_sha256 are read from the authenticated
# top level and never from a value a change of keys could carry. Read only after a 0 return.
RELEASE_FIELDS=''

# base64url without padding -> bytes on stdout (binary stays out of variables).
release_unb64() {
  local s=${1//-/+}
  s=${s//_//}
  case $((${#s} % 4)) in
    2) s+='==' ;;
    3) s+='=' ;;
  esac
  printf '%s' "$s" | openssl base64 -d -A 2>/dev/null
}

# A PEM Ed25519 public key for base64url raw key $1, written to $2. Non-zero unless 32 bytes.
release_pubkey_pem() {
  local raw=$2.raw std
  release_unb64 "$1" >"$raw" 2>/dev/null || :
  if [ "$(wc -c <"$raw")" -ne 32 ]; then
    rm -f "$raw"
    return 1
  fi
  std=$(openssl base64 -A <"$raw")
  rm -f "$raw"
  printf -- '-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA%s\n-----END PUBLIC KEY-----\n' "$std" >"$2"
}

# release_verify_sig <input-file> <sig-base64url> <key-base64url> : 0 if the signature is valid.
release_verify_sig() {
  local dir rc=1
  dir=$(mktemp -d)
  if release_pubkey_pem "$3" "$dir/pub.pem"; then
    release_unb64 "$2" >"$dir/sig" 2>/dev/null || :
    if [ "$(wc -c <"$dir/sig")" -eq 64 ] &&
      openssl pkeyutl -verify -pubin -inkey "$dir/pub.pem" -rawin -in "$1" -sigfile "$dir/sig" \
        >/dev/null 2>&1; then
      rc=0
    fi
  fi
  rm -rf "$dir"
  return $rc
}

# Cuts the signed one-line object $1 into the text its signature covers (RELEASE_SIGNED) and the
# signature (RELEASE_SIG). The 86 characters of the signature are all that may stand behind the
# signed text: anybody could put words of their own there, between a real text and its signature.
release_split() {
  [[ $1 =~ ^(\{.+),\"sig\":\"([A-Za-z0-9_-]{86})\"\}$ ]] || return 1
  RELEASE_SIGNED="${BASH_REMATCH[1]}}"
  RELEASE_SIG=${BASH_REMATCH[2]}
}

# release_verified <object-text> <key>... : 0 if the object's signature verifies under one of
# the keys. What it is a signature of, the caller reads in RELEASE_SIGNED, not in the object.
release_verified() {
  local dir key rc=1
  release_split "$1" || return 1
  shift
  dir=$(mktemp -d)
  printf '%s' "$RELEASE_SIGNED" >"$dir/in"
  for key in "$@"; do
    if release_verify_sig "$dir/in" "$RELEASE_SIG" "$key"; then
      rc=0
      break
    fi
  done
  rm -rf "$dir"
  return $rc
}

# verify_manifest <manifest-text> : 0 if signed by the trusted chain (RELEASE_KEYS, then the
# next_keys changes it carries) and every field is well formed. Agrees with the module's
# reader on every test vector.
verify_manifest() {
  local m=${1%$'\n'} entries entry fields RELEASE_SIGNED RELEASE_SIG
  local change="^\\{\"ctx\":\"$RELEASE_KEYS_CTX\",\"keys\":\\[\"([A-Za-z0-9_-]{43})\",\"([A-Za-z0-9_-]{43})\"\\][,}]"
  [[ $m != *$'\n'* ]] || return 1
  [ "${#m}" -le 65536 ] || return 1
  release_split "$m" || return 1
  local -a current=("${RELEASE_KEYS[@]}")
  [ "${#current[@]}" -ge 1 ] || return 1
  # The manifest without its changes of keys, where its own fields are looked up.
  fields=$RELEASE_SIGNED
  if [[ $fields == *'"next_keys":['* ]]; then
    entries=${fields#*'"next_keys":['}
    [[ $entries == *'],"release":'* ]] || return 1
    fields=${fields%%'"next_keys":['*}'"release":'${entries#*'],"release":'}
    entries=${entries%%'],"release":'*}
    while [ -n "$entries" ]; do
      if [[ $entries == *'},{'* ]]; then
        entry=${entries%%'},{'*}'}'
        entries='{'${entries#*'},{'}
      else
        entry=$entries
        entries=''
      fi
      # Signed, and a change of keys: not another text that was signed with the same key.
      if release_verified "$entry" "${current[@]}" && [[ $RELEASE_SIGNED =~ $change ]]; then
        current=("${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}")
      fi
    done
  fi
  release_verified "$m" "${current[@]}" || return 1
  [[ $fields == *"\"ctx\":\"$RELEASE_CTX\""* ]] || return 1
  local rel sec
  rel=$(release_tail_int "$fields" release)
  { [ -n "$rel" ] && [ "$rel" -ge 1 ] && [ "$rel" -le 1000000 ]; } || return 1
  sec=$(release_tail_int "$fields" security)
  { [ -n "$sec" ] && [ "$sec" -ge 0 ] && [ "$sec" -le "$rel" ]; } || return 1
  [[ $fields =~ \"archive_size\":[0-9]{1,15}[,}] ]] || return 1
  [[ $fields =~ \"date\":\"20[0-9][0-9]-[0-9][0-9]-[0-9][0-9]\" ]] || return 1
  [[ $fields =~ \"commit\":\"[0-9a-f]{40}\" ]] || return 1
  [[ $fields =~ \"archive_sha256\":\"[0-9a-f]{64}\" ]] || return 1
  [[ $fields =~ \"install_sha256\":\"[0-9a-f]{64}\" ]] || return 1
  # What the caller reads its fields from, now that they are all checked.
  RELEASE_FIELDS=$fields
}

# The hex-string value of field $2 in verified manifest text $1. commit and archive_sha256 sort
# before next_keys, so the first match is the manifest's own.
release_hex() {
  if [[ $1 =~ \"$2\":\"([0-9a-f]+)\" ]]; then printf '%s' "${BASH_REMATCH[1]}"; fi
}

# The archive_size in verified manifest text $1, which sorts before next_keys too.
release_size() {
  if [[ $1 =~ \"archive_size\":([0-9]{1,15})[,}] ]]; then printf '%s' "$((10#${BASH_REMATCH[1]}))"; fi
}

# The integer value of the LAST "$2": in $1, for release and security: they sort after
# next_keys, so the manifest's own value is the last one in the text, and a same-named field a
# change of keys inside next_keys carries (earlier in the text) is never taken.
release_tail_int() {
  local tail=${1##*\"$2\":}
  if [[ $tail =~ ^([0-9]{1,7})[,}] ]]; then printf '%s' "${BASH_REMATCH[1]}"; fi
}

# ---- Running from a downloaded install.sh: fetch the source first --------------

in_source_tree() {
  [ -f "$here/compose.yaml" ] &&
    [ -f "$root/server/synapse-modules/usir_synapse/__init__.py" ] &&
    [ -f "$root/server/deploy/dev/synapse/baseline.yaml" ] &&
    [ -f "$root/web/admin/Dockerfile" ]
}

bootstrap() {
  local ref="" from="" home="$DEFAULT_HOME" previous="" arg
  for arg in "$@"; do
    case $previous in
      --ref) ref=$arg ;;
      --from) from=$arg ;;
      --home) home=$arg ;;
    esac
    previous=$arg
  done
  { [ -z "$ref" ] || [ -z "$from" ]; } || die "--ref 和 --from 不能一起用" 2
  command -v curl >/dev/null || die "需要 curl：apt-get install -y curl"
  command -v tar >/dev/null || die "需要 tar"
  if [ -n "$ref" ]; then
    warn "按 --ref 装的是没有签名的版本（$ref），只给开发和测试用"
    bootstrap_ref "$ref" "$@"
  elif [ -n "$from" ] || [ "${#RELEASE_KEYS[@]}" -gt 0 ]; then
    bootstrap_signed "$from" "$home" "$@"
  else
    bootstrap_ref "$DEFAULT_REF" "$@"
  fi
}

# Downloads the whole repository at a commit-ish from GitHub and runs its install.sh. No
# signature: --ref, or main before the project has release keys (ADR 0022, item 11).
bootstrap_ref() {
  local ref=$1 sha tmp
  shift
  [[ $ref =~ ^[A-Za-z0-9._/-]+$ ]] || die "--ref 的值不对：$ref" 2
  say "下载 U社 服务器的源码（$ref）"
  sha=$(curl -fsSL -H 'Accept: application/vnd.github.sha' \
    "https://api.github.com/repos/$REPOSITORY/commits/$ref") ||
    die "从 GitHub 取不到版本 $ref，原因见上面：422 是没有这个版本，403 是这个地址一小时里问得太多，别的多半是连不上"
  [[ $sha =~ ^[0-9a-f]{40}$ ]] || die "GitHub 返回的提交编号不对"
  tmp=$(mktemp -d)
  curl -fsSL "https://codeload.github.com/$REPOSITORY/tar.gz/$sha" |
    tar -xz --strip-components=1 -C "$tmp" || die "源码没有下载下来，原因见上面"
  USIR_SOURCE_REVISION=$sha USIR_SOURCE_TMP=$tmp exec bash "$tmp/server/deploy/install.sh" "$@"
}

# fetch URL FILE BYTES: downloads URL into FILE and gives up past BYTES. What it brings is
# checked afterwards; without a limit it could have filled the disk by then. (curl's own
# --max-filesize does not stop a server that hides the size, before curl 8.4.)
fetch() {
  local status=0
  curl -fsSL "$1" | head -c "$(($3 + 1))" >"$2" || status=$?
  if [ "$(wc -c <"$2")" -gt "$3" ]; then
    warn "$1 给的比应有的大，过了 $3 字节就不再下载"
    status=1
  fi
  return $status
}

# Fetches the signed release manifest and package (from GitHub, or the directory or URL of
# --from), checks the signature and the package's size and SHA-256, and runs the package's
# install.sh, which keeps the manifest at $HOME_DIR/signed-release.json (ADR 0022, item 3).
bootstrap_signed() {
  local from=$1 home=$2 tmp m release want size src url installed
  shift 2
  [ "${#RELEASE_KEYS[@]}" -gt 0 ] ||
    die "这个版本还没有发布公钥，核对不了签名。要装没有签名的提交：--ref <提交>，风险自负" 2
  tmp=$(mktemp -d)
  if [ -z "$from" ]; then
    url="https://raw.githubusercontent.com/$REPOSITORY/$DEFAULT_REF/server/deploy/signed-release.json"
    fetch "$url" "$tmp/signed-release.json" 65536 2>/dev/null ||
      die "还没有签好的版本（取不到清单）。公钥刚生成、第一份清单还没合并时会这样，或者连不上。要装没有签名的提交：--ref <提交>，风险自负"
  elif [[ $from == https://* ]]; then
    fetch "${from%/}/signed-release.json" "$tmp/signed-release.json" 65536 ||
      die "从 $from 取不到 signed-release.json"
  else
    [ -f "$from/signed-release.json" ] || die "$from 里没有 signed-release.json" 2
    cp "$from/signed-release.json" "$tmp/signed-release.json"
  fi
  m=$(cat "$tmp/signed-release.json")
  verify_manifest "$m" || die "发布清单的签名核对不通过，没有安装"
  # Read from verify_manifest's checked fields, not the whole object. release by its last match:
  # it sorts after next_keys, so a change of keys there cannot shadow it. The other three sort
  # before next_keys, so their first match is the manifest's own.
  release=$(release_tail_int "$RELEASE_FIELDS" release)
  # Never go back to a release older than the one already installed (ADR 0022, item 4). The
  # installed manifest was verified when it was written; here it is only read for its number.
  if [ -f "$home/signed-release.json" ]; then
    installed=$(release_tail_int "$(cat "$home/signed-release.json")" release)
    [ -z "$installed" ] || [ "$release" -ge "$installed" ] ||
      die "装着的已经是第 $installed 版，不会退回更旧的第 $release 版"
  fi
  want=$(release_hex "$RELEASE_FIELDS" archive_sha256)
  size=$(release_size "$RELEASE_FIELDS")
  if [ -z "$from" ]; then
    url="https://github.com/$REPOSITORY/releases/download/server-v$release/usir-server-$release.tar.gz"
    fetch "$url" "$tmp/pkg.tar.gz" "$size" || die "取不到第 $release 版的代码包，原因见上面"
  elif [[ $from == https://* ]]; then
    fetch "${from%/}/usir-server-$release.tar.gz" "$tmp/pkg.tar.gz" "$size" ||
      die "从 $from 取不到 usir-server-$release.tar.gz"
  else
    [ -f "$from/usir-server-$release.tar.gz" ] || die "$from 里没有 usir-server-$release.tar.gz" 2
    cp "$from/usir-server-$release.tar.gz" "$tmp/pkg.tar.gz"
  fi
  [ "$(wc -c <"$tmp/pkg.tar.gz")" -eq "$size" ] || die "代码包的大小和清单不符，没有安装"
  [ "$(sha256sum "$tmp/pkg.tar.gz" | cut -d' ' -f1)" = "$want" ] ||
    die "代码包的 SHA-256 和清单不符，没有安装"
  src=$tmp/src
  mkdir "$src"
  tar -xzf "$tmp/pkg.tar.gz" -C "$src" --strip-components=1 || die "代码包解不开"
  say "装的是签名核对过的第 $release 版"
  USIR_SIGNED_MANIFEST=$tmp/signed-release.json USIR_SOURCE_REVISION=$(release_hex "$RELEASE_FIELDS" commit) \
    USIR_SOURCE_TMP=$tmp exec bash "$src/server/deploy/install.sh" "$@"
}

if ! in_source_tree; then
  [ -z "${USIR_SOURCE_TMP:-}" ] || die "下载的代码包里缺文件，装不了（这是程序的问题，不是你的）"
  bootstrap "$@"
fi
if [ -n "${USIR_SOURCE_TMP:-}" ]; then
  trap 'rm -rf "$USIR_SOURCE_TMP"' EXIT
fi

# ---- Options ------------------------------------------------------------------

HOME_DIR=$DEFAULT_HOME
CHECK_ONLY=0
NO_SMTP=0
NO_BACKUP=0
SMTP_PASSWORD_FILE=""
SMS_TOKEN_FILE=""
BACKUP_COPY_SECRET_FILE=""
RESTORE_FILE=""
BACKUP_KEY=""
LOGOUT_ALL=0
NEW_SECRETS=0
declare -A ARG=()

parse_args() {
  while [ $# -gt 0 ]; do
    case $1 in
      --domain | --tls | --public-ip | --invites | --smtp-host | --smtp-port | --smtp-security | \
        --smtp-user | --mail-from | --google-client-ids | --apple-client-ids | --sms-url | \
        --sms-signature | --directory-url | --directory-domain | --directory-admin | \
        --site-domain | --site-google-client-id | --site-apple-client-id | \
        --push-domain | --push-app-id | --push-apns-key-file | \
        --push-apns-key-id | --push-apns-team-id | --push-endpoints | --push-contact | \
        --operator-email | --update-check | --delayed-events | --admin-from | \
        --backup-daily | --backup-keep | --backup-copy-url | --backup-copy-key-id | \
        --backup-copy-keep | --backup-copy-region)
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
      --sms-token-file)
        [ $# -ge 2 ] || die "$1 后面要跟一个值" 2
        SMS_TOKEN_FILE=$2
        shift 2
        ;;
      --backup-copy-secret-file)
        [ $# -ge 2 ] || die "$1 后面要跟一个值" 2
        BACKUP_COPY_SECRET_FILE=$2
        shift 2
        ;;
      --ref | --from)
        [ $# -ge 2 ] || die "$1 后面要跟一个值" 2
        # bootstrap has followed them, and gives the install.sh that it downloaded the same options.
        [ -n "${USIR_SOURCE_TMP:-}" ] || die "$1 在仓库里运行时不能用：装的就是这里的源码" 2
        shift 2
        ;;
      --restore | --backup-key)
        [ $# -ge 2 ] || die "$1 后面要跟一个值" 2
        [ -f "$2" ] || die "$1 的文件不存在：$2" 2
        if [ "$1" = --restore ]; then
          RESTORE_FILE=$(realpath -- "$2")
        else
          BACKUP_KEY=$(realpath -- "$2")
        fi
        shift 2
        ;;
      --no-smtp)
        NO_SMTP=1
        shift
        ;;
      --no-backup)
        NO_BACKUP=1
        shift
        ;;
      --logout-all)
        LOGOUT_ALL=1
        shift
        ;;
      --new-secrets)
        NEW_SECRETS=1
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
  if [ -n "$RESTORE_FILE" ] && [ -z "$BACKUP_KEY" ]; then
    die "--restore 要用 --backup-key 给出备份的密钥（原来那台服务器的 secrets/backup_key）" 2
  fi
  if [ -n "$BACKUP_KEY" ] && [ -z "$RESTORE_FILE" ]; then
    die "--backup-key 只和 --restore 一起用" 2
  fi
  if [ "$LOGOUT_ALL" = 1 ] && [ -z "$RESTORE_FILE" ]; then
    die "--logout-all 只和 --restore 一起用。装好的服务器：$HOME_DIR/bin/logout-all" 2
  fi
  if [ -n "$RESTORE_FILE" ] && [ "$CHECK_ONLY" = 1 ]; then
    die "--restore 和 --check 不能一起用" 2
  fi
  if [ "$NEW_SECRETS" = 1 ] && [ "$CHECK_ONLY" = 1 ]; then
    die "--new-secrets 和 --check 不能一起用" 2
  fi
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

# An address or a range (203.0.113.0/24) as Caddy reads them: no leading zeros, no zone, and
# no IPv4 address at the end of one of IPv6. In lower case.
ip_range() {
  local ip=${1%%/*} bits=1 count=0 part
  local -a parts
  if [[ $1 == */* ]]; then
    bits=${1#*/}
    [[ $bits =~ ^[1-9][0-9]{0,2}$ ]] || return 1
  fi
  if valid_ipv4 "$ip"; then
    [[ .$ip != *.0[0-9]* ]] && [ "$bits" -le 32 ]
    return
  fi
  # Eight groups, or up to seven and one "::" for all that are left out.
  [[ $ip =~ ^(::|[0-9a-f])[0-9a-f:]*$ && $ip =~ (::|[0-9a-f])$ && $ip == *:* ]] || return 1
  [[ $ip != *:::* && $ip != *::*::* ]] || return 1
  IFS=: read -r -a parts <<<"$ip"
  for part in "${parts[@]}"; do
    [ "${#part}" -le 4 ] || return 1
    [ -z "$part" ] || count=$((count + 1))
  done
  if [[ $ip == *::* ]]; then [ "$count" -le 7 ]; else [ "$count" = 8 ]; fi && [ "$bits" -le 128 ]
}

# A host name with a dot in it, in lower case.
domain_name() {
  [ "${#1}" -le 253 ] &&
    [[ $1 =~ ^([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]([a-z0-9-]{0,61}[a-z0-9])?$ ]]
}

# No quotes, backslashes or line breaks: values are written into .env between
# single quotes and into YAML between double quotes.
plain() { [[ $1 != *[\'\"\\]* && $1 != *$'\n'* ]]; }

# The usual port for mail that is encrypted in this way. There is none for "none", which is
# for the dev environment's Mailpit: mail is sent encrypted only (threat model wp1-login).
mail_port() {
  case $1 in
    starttls) echo 587 ;;
    tls) echo 465 ;;
    *) return 1 ;;
  esac
}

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
  domain_name "$DOMAIN" || die "服务器名要是一个域名，比如 hs1.example.org：$DOMAIN" 2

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
    local usual_port
    usual_port=$(mail_port "$SMTP_SECURITY") ||
      die "--smtp-security 只能是 starttls 或 tls：验证码不能不加密地发出去" 2
    SMTP_PORT=$(pick --smtp-port USIR_SMTP_PORT "$usual_port")
    # Another way to encrypt than last time, and no word about the port: the usual one of
    # the old way goes with it. One that the operator chose stays.
    if [ -z "${ARG[--smtp-port]+set}" ] &&
      [ "$SMTP_PORT" = "$(mail_port "$(stored USIR_SMTP_SECURITY)")" ]; then
      SMTP_PORT=$usual_port
    fi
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
  load_update_settings
  load_backup_settings
  load_backup_copy_settings
  load_admin_from
  load_official_settings
  load_push_settings
  load_directory_settings
  load_site_settings
}

email_address() { [[ $1 =~ ^[A-Za-z0-9._%+-]{1,64}@[A-Za-z0-9.-]{1,253}$ ]]; }

# When this machine makes a backup every day, and how many of those stay (schedule_backup).
load_backup_settings() {
  BACKUP_DAILY=$(pick --backup-daily USIR_BACKUP_DAILY)
  BACKUP_KEEP=$(pick --backup-keep USIR_BACKUP_KEEP)
  if [ -z "$BACKUP_DAILY" ]; then
    [ -z "${ARG[--backup-keep]:-}" ] || die "--backup-keep 要和 --backup-daily 一起给" 2
    BACKUP_KEEP=""
    return 0
  fi
  [[ $BACKUP_DAILY =~ ^([01][0-9]|2[0-3]):[0-5][0-9]$ ]] ||
    die "--backup-daily 要是一天里的钟点，比如 03:30：$BACKUP_DAILY" 2
  BACKUP_KEEP=${BACKUP_KEEP:-7}
  [[ $BACKUP_KEEP =~ ^[1-9][0-9]{0,3}$ ]] || die "--backup-keep 要是 1 到 9999 之间的整数：$BACKUP_KEEP" 2
}

# The bucket in cloud storage where bin/backup stores each backup once more (copy_backup.py).
# A number that was not given is not written down: it follows --backup-keep then. The key
# itself is never sent there, so it stays when only the address changes.
load_backup_copy_settings() {
  local option given=$BACKUP_COPY_SECRET_FILE
  BACKUP_COPY_URL=$(pick --backup-copy-url USIR_BACKUP_COPY_URL)
  BACKUP_COPY_URL=${BACKUP_COPY_URL%/}
  if [ -z "$BACKUP_COPY_URL" ]; then
    for option in key-id keep region; do given+=${ARG[--backup-copy-$option]:-}; done
    [ -z "$given" ] || die "云存储的其他选项要和 --backup-copy-url 一起给" 2
    BACKUP_COPY_KEY_ID="" BACKUP_COPY_KEEP="" BACKUP_COPY_REGION=""
    return 0
  fi
  https_url "$BACKUP_COPY_URL" && [[ $BACKUP_COPY_URL =~ ^https://[^/]+(/[^/]+)?$ ]] ||
    die "--backup-copy-url 要是 https 的网址，里面有桶的名字，不带参数，比如 https://my-backups.s3.eu-central-1.amazonaws.com，或者 https://s3.example.org/my-backups：$BACKUP_COPY_URL" 2
  BACKUP_COPY_KEY_ID=$(pick --backup-copy-key-id USIR_BACKUP_COPY_KEY_ID)
  [[ $BACKUP_COPY_KEY_ID =~ ^[A-Za-z0-9._+=@-]{1,128}$ ]] ||
    die "--backup-copy-url 要和 --backup-copy-key-id 一起给：云存储给的密钥的 ID，不是密钥本身" 2
  if [ -n "$BACKUP_COPY_SECRET_FILE" ]; then
    [ -s "$BACKUP_COPY_SECRET_FILE" ] ||
      die "读不到 --backup-copy-secret-file：$BACKUP_COPY_SECRET_FILE" 2
  elif [ "$BACKUP_COPY_KEY_ID" != "$(stored USIR_BACKUP_COPY_KEY_ID)" ] ||
    [ ! -s "$HOME_DIR/secrets/backup_copy_secret" ]; then
    die "--backup-copy-key-id 要和 --backup-copy-secret-file 一起给：存着这把密钥的文件" 2
  fi
  BACKUP_COPY_KEEP=$(pick --backup-copy-keep USIR_BACKUP_COPY_KEEP)
  [ -z "$BACKUP_COPY_KEEP" ] || [[ $BACKUP_COPY_KEEP =~ ^[1-9][0-9]{0,3}$ ]] ||
    die "--backup-copy-keep 要是 1 到 9999 之间的整数：$BACKUP_COPY_KEEP" 2
  # The region of the address before is not that of another.
  BACKUP_COPY_REGION=${ARG[--backup-copy-region]:-}
  if [ -z "${ARG[--backup-copy-region]+set}" ] &&
    [ "$BACKUP_COPY_URL" = "$(stored USIR_BACKUP_COPY_URL)" ]; then
    BACKUP_COPY_REGION=$(stored USIR_BACKUP_COPY_REGION)
  fi
  [[ $BACKUP_COPY_REGION =~ ^[A-Za-z0-9-]{0,64}$ ]] ||
    die "--backup-copy-region 要是区域的名字，比如 eu-central-1：$BACKUP_COPY_REGION" 2
}

# Whether the server looks for newer versions, and whom it writes to about a
# security update and about new reports.
load_update_settings() {
  UPDATE_CHECK=$(pick --update-check USIR_UPDATE_CHECK yes)
  OPERATOR_EMAIL=$(pick --operator-email USIR_OPERATOR_EMAIL)
  DELAYED_EVENTS=$(pick --delayed-events USIR_DELAYED_EVENTS)
  case $UPDATE_CHECK in yes | no) ;; *) die "--update-check 只能是 yes 或 no" 2 ;; esac
  [ -z "$DELAYED_EVENTS" ] || [[ $DELAYED_EVENTS =~ ^[0-9]+[smhdwy]?$ ]] ||
    die "--delayed-events 要是一段时长，比如 2d、12h、30m（数字后面可带 s/m/h/d/w/y）：$DELAYED_EVENTS" 2
  [ -z "$OPERATOR_EMAIL" ] || email_address "$OPERATOR_EMAIL" ||
    die "--operator-email 要是一个邮箱地址：$OPERATOR_EMAIL" 2
  if [ -z "$SMTP_HOST" ]; then
    [ -z "${ARG[--operator-email]:-}" ] || die "--operator-email 要有发邮件的服务器（--smtp-host）" 2
    OPERATOR_EMAIL=""
  fi
}

# Who may open the back end, for the ingress proxy (admin_from in the Caddyfile): its
# addresses and ranges, separated by spaces, as it takes them. None: everybody. An empty
# value given now removes what was set before.
load_admin_from() {
  local range
  local -a ranges
  ADMIN_FROM=$(pick --admin-from USIR_ADMIN_FROM)
  ADMIN_FROM=${ADMIN_FROM,,}
  read -r -a ranges <<<"${ADMIN_FROM//[,$'\n\t']/ }"
  [ "${#ranges[@]}" -le 50 ] || die "--admin-from 最多写 50 个，改成写网段" 2
  for range in "${ranges[@]}"; do
    ip_range "$range" ||
      die "--admin-from 要是 IP 地址或者网段，用逗号分开，比如 203.0.113.7,2001:db8:1::/48：$range" 2
  done
  ADMIN_FROM="${ranges[*]}"
}

# An https URL with a host name, a port and a path at most. No secret belongs in
# a URL: everyone on the machine can read .env and server.yaml.
https_url() {
  [[ $1 =~ ^https://[A-Za-z0-9]([A-Za-z0-9.-]*[A-Za-z0-9])?(:([0-9]{1,5}))?(/[A-Za-z0-9._~/-]*)?$ ]] &&
    [ "$((10#${BASH_REMATCH[3]:-443}))" -le 65535 ]
}

# The same, or http to a gateway on this machine.
sms_url() { https_url "$1" || { [[ $1 == http://127.0.0.1[:/]* ]] && https_url "https${1#http}"; }; }

# 1 to 20 client IDs, none twice: what usir_synapse.auth.oidc takes.
client_ids() {
  local -a ids
  [[ $1 =~ ^[A-Za-z0-9._-]{1,200}(,[A-Za-z0-9._-]{1,200})*$ ]] || return 1
  IFS=, read -r -a ids <<<"$1"
  [ "${#ids[@]}" -le 20 ] && [ -z "$(printf '%s\n' "${ids[@]}" | sort | uniq -d)" ]
}

# 2 to 18 characters.
sms_signature() {
  plain "$1" && [[ ! $1 =~ [][【】[:space:]] ]] && [ "${#1}" -ge 2 ] && [ "${#1}" -le 18 ]
}

# built_in NAME: what the apps of this version have in them (contracts/constants.yaml).
built_in() { sed -n "s/^export const $1 = \"\(.*\)\";\$/\1/p" "$root/web/shared/constants.ts"; }

# decided NAME: whether that is the real value, and not one that holds its place.
decided() {
  ! grep -B 1 "^export const $1 = " "$root/web/shared/constants.ts" | grep -qF "A placeholder. */"
}

# client_ids_of IDS NAME...: the word app stands for these of the values built in. Written
# down as that word, it follows the app from version to version.
client_ids_of() {
  local ids=$1 name
  shift
  if [ "$ids" = app ]; then
    ids=""
    for name in "$@"; do ids+=,$(built_in "$name"); done
    ids=${ids#,}
  fi
  printf '%s' "$ids"
}

# Accounts of Google and Apple and codes by SMS. An empty value given now removes what
# was set before.
load_official_settings() {
  GOOGLE_CLIENT_IDS=$(pick --google-client-ids USIR_GOOGLE_CLIENT_IDS)
  APPLE_CLIENT_IDS=$(pick --apple-client-ids USIR_APPLE_CLIENT_IDS)
  [ -z "$GOOGLE_CLIENT_IDS" ] || client_ids "$GOOGLE_CLIENT_IDS" ||
    die "--google-client-ids 要是客户端 ID，用逗号分开，不能重复，最多 20 个：$GOOGLE_CLIENT_IDS" 2
  [ -z "$APPLE_CLIENT_IDS" ] || client_ids "$APPLE_CLIENT_IDS" ||
    die "--apple-client-ids 要是 bundle ID 和 Services ID，用逗号分开，不能重复，最多 20 个：$APPLE_CLIENT_IDS" 2
  [ "$GOOGLE_CLIENT_IDS" != app ] || decided GOOGLE_WEB_CLIENT_ID ||
    die "--google-client-ids app：App 里还没有写上 Google 的编号，U社 正式上线以后才能用" 2
  [ "$APPLE_CLIENT_IDS" != app ] || decided APPLE_SERVICES_ID ||
    die "--apple-client-ids app：App 里还没有写上 Apple 的编号，U社 正式上线以后才能用" 2

  SMS_URL=$(pick --sms-url USIR_SMS_URL)
  SMS_SIGNATURE=$(pick --sms-signature USIR_SMS_SIGNATURE U社)
  if [ -n "$SMS_URL" ]; then
    sms_url "$SMS_URL" ||
      die "--sms-url 要是 https 的网址（本机上的网关可以用 http://127.0.0.1），不带参数，令牌用 --sms-token-file 给：$SMS_URL" 2
    sms_signature "$SMS_SIGNATURE" ||
      die "--sms-signature 要是 2 到 18 个字，不能有空格、引号和方括号：$SMS_SIGNATURE" 2
  elif [ -n "${ARG[--sms-signature]:-}$SMS_TOKEN_FILE" ]; then
    die "短信的其他选项要和 --sms-url 一起给" 2
  else
    SMS_SIGNATURE=""
  fi
  if [ -n "$SMS_TOKEN_FILE" ] && [ ! -s "$SMS_TOKEN_FILE" ]; then
    die "读不到 --sms-token-file：$SMS_TOKEN_FILE" 2
  fi
}

# Apple's .p8: a private key on P-256. Only its public half is printed and looked at.
apns_key() { grep -q 'prime256v1' <<<"$(openssl pkey -in "$1" -noout -text_pub 2>/dev/null)"; }

# 1 to 50 push services. The gateway compares each with the host and port of an
# endpoint, and takes an empty list for "everywhere": a "*" on its own, a host
# without a dot and an address are not taken, for whoever posts to the gateway
# names the endpoint, and could have it call this machine and its neighbours.
push_endpoints() {
  local entry host port
  local -a entries
  [[ $1 != *[[:space:]]* && $1 != *,,* && $1 != ,* && $1 != *, ]] || return 1
  IFS=, read -r -a entries <<<"$1"
  [ "${#entries[@]}" -ge 1 ] && [ "${#entries[@]}" -le 50 ] || return 1
  for entry in "${entries[@]}"; do
    host=${entry%%:*} port=443
    [ "$host" = "$entry" ] || port=${entry#*:}
    domain_name "${host#\*.}" && [[ $port =~ ^[0-9]{1,5}$ ]] &&
      [ "$((10#$port))" -ge 1 ] && [ "$((10#$port))" -le 65535 ] || return 1
  done
}

# The push gateway (docs/adr/0012-push-gateway.md). What is kept is what was
# given: a later version's defaults then apply. APNS_KEY_FILE is the new key
# file, "" for the one in secrets/push; HAS_APNS whether the gateway will have it.
load_push_settings() {
  local option stored_push=$HOME_DIR/secrets/push
  PUSH_DOMAIN=$(pick --push-domain USIR_PUSH_DOMAIN)
  PUSH_DOMAIN=${PUSH_DOMAIN,,}
  PUSH_APP_ID="" PUSH_ENDPOINTS="" PUSH_CONTACT="" PUSH_APNS_KEY_ID="" PUSH_APNS_TEAM_ID=""
  APNS_KEY_FILE="" HAS_APNS=0
  if [ -z "$PUSH_DOMAIN" ]; then
    for option in "${!ARG[@]}"; do
      [[ $option != --push-* || $option = --push-domain || -z ${ARG[$option]} ]] ||
        die "推送的其他选项要和 --push-domain 一起给" 2
    done
    return 0
  fi
  domain_name "$PUSH_DOMAIN" && [ "$PUSH_DOMAIN" != "$DOMAIN" ] ||
    die "--push-domain 要是一个域名，和服务器名不同，比如 push.$DOMAIN：$PUSH_DOMAIN" 2
  command -v openssl >/dev/null || die "缺少命令 openssl（推送网关的密钥用它）：apt-get install openssl"

  PUSH_APP_ID=$(pick --push-app-id USIR_PUSH_APP_ID)
  PUSH_ENDPOINTS=$(pick --push-endpoints USIR_PUSH_ENDPOINTS)
  PUSH_ENDPOINTS=${PUSH_ENDPOINTS,,}
  PUSH_CONTACT=$(pick --push-contact USIR_PUSH_CONTACT)
  [[ ${PUSH_APP_ID:-$DEFAULT_PUSH_APP_ID} =~ ^[A-Za-z][A-Za-z0-9_-]*(\.[A-Za-z0-9_-]+)+$ ]] &&
    [ "${#PUSH_APP_ID}" -le 150 ] ||
    die "--push-app-id 要是 App 的标识，比如 $DEFAULT_PUSH_APP_ID：$PUSH_APP_ID" 2
  push_endpoints "${PUSH_ENDPOINTS:-$DEFAULT_PUSH_ENDPOINTS}" ||
    die "--push-endpoints 要是推送服务的主机名，用逗号分开，可以带端口，*. 只能放在开头，不能是 IP 地址：$PUSH_ENDPOINTS" 2
  email_address "${PUSH_CONTACT:-postmaster@$DOMAIN}" ||
    die "--push-contact 要是一个邮箱地址：$PUSH_CONTACT" 2

  if [ -n "${ARG[--push-apns-key-file]:-}" ]; then
    APNS_KEY_FILE=${ARG[--push-apns-key-file]}
    [ -r "$APNS_KEY_FILE" ] && apns_key "$APNS_KEY_FILE" ||
      die "--push-apns-key-file 要是苹果推送的密钥，下载的那个 .p8 文件：$APNS_KEY_FILE" 2
    HAS_APNS=1
  elif [ -z "${ARG[--push-apns-key-file]+set}" ] && [ -s "$stored_push/apns_key.p8" ]; then
    HAS_APNS=1
  fi
  if [ "$HAS_APNS" = 1 ]; then
    PUSH_APNS_KEY_ID=$(pick --push-apns-key-id USIR_PUSH_APNS_KEY_ID)
    PUSH_APNS_TEAM_ID=$(pick --push-apns-team-id USIR_PUSH_APNS_TEAM_ID)
    [[ $PUSH_APNS_KEY_ID =~ ^[A-Z0-9]{10}$ && $PUSH_APNS_TEAM_ID =~ ^[A-Z0-9]{10}$ ]] ||
      die "苹果推送的密钥要和 --push-apns-key-id、--push-apns-team-id 一起给，都是 10 个大写字母和数字" 2
  elif [ -n "${ARG[--push-apns-key-id]:-}${ARG[--push-apns-team-id]:-}" ]; then
    die "--push-apns-key-id 和 --push-apns-team-id 要和 --push-apns-key-file 一起给" 2
  fi
}

# The project's own directory, once there is a real name for its server (docs/launch.md):
# always under that name, so that a server which was told nothing knows where it is.
official_directory() {
  ! decided OFFICIAL_SERVER_NAME || printf 'https://directory.%s' "$(built_in OFFICIAL_SERVER_NAME)"
}

# The community directory: the one on this server (DIRECTORY_DOMAIN,
# docs/adr/0024-official-directory.md), whose URL follows from its name and which this
# server's backend manages; or one elsewhere, the project's unless told otherwise. Of the
# latter two DIRECTORY_SETTING is written down: a URL, nothing for the project's, which
# follows the version, and none after an empty value, which the next run would otherwise
# take for nothing said.
load_directory_settings() {
  DIRECTORY_DOMAIN=$(pick --directory-domain USIR_DIRECTORY_DOMAIN)
  DIRECTORY_DOMAIN=${DIRECTORY_DOMAIN,,}
  if [ -n "$DIRECTORY_DOMAIN" ]; then
    domain_name "$DIRECTORY_DOMAIN" && [ "$DIRECTORY_DOMAIN" != "$DOMAIN" ] &&
      [ "$DIRECTORY_DOMAIN" != "$PUSH_DOMAIN" ] ||
      die "--directory-domain 要是一个域名，和服务器名、推送网关的域名都不同，比如 directory.$DOMAIN：$DIRECTORY_DOMAIN" 2
    [ -z "${ARG[--directory-url]:-}${ARG[--directory-admin]:-}" ] ||
      die "目录装在这台服务器上时（--directory-domain $DIRECTORY_DOMAIN），不能再给 --directory-url 和 --directory-admin。改用别处的目录，先给 --directory-domain \"\"" 2
    DIRECTORY_SETTING=""
    DIRECTORY_URL=https://$DIRECTORY_DOMAIN
    DIRECTORY_ADMIN=yes
    return 0
  fi
  DIRECTORY_SETTING=$(pick --directory-url USIR_DIRECTORY_URL)
  DIRECTORY_SETTING=${DIRECTORY_SETTING%/}
  if [ -n "${ARG[--directory-url]+set}" ]; then DIRECTORY_SETTING=${DIRECTORY_SETTING:-none}; fi
  case $DIRECTORY_SETTING in
    "") DIRECTORY_URL=$(official_directory) ;;
    none) DIRECTORY_URL="" ;;
    *)
      https_url "$DIRECTORY_SETTING" ||
        die "--directory-url 要是目录的 https 网址，比如 https://directory.example.org：$DIRECTORY_SETTING" 2
      DIRECTORY_URL=$DIRECTORY_SETTING
      ;;
  esac
  DIRECTORY_ADMIN=$(pick --directory-admin USIR_DIRECTORY_ADMIN no)
  case $DIRECTORY_ADMIN in yes | no) ;; *) die "--directory-admin 只能是 yes 或 no" 2 ;; esac
  # Whoever manages a directory from here says which one.
  if [ "$DIRECTORY_ADMIN" = yes ] && [ "${DIRECTORY_SETTING:-none}" = none ]; then
    [ -z "${ARG[--directory-admin]:-}" ] || die "--directory-admin yes 要有 --directory-url" 2
    DIRECTORY_ADMIN=no
  fi
}

# The website (docs/adr/0025-official-website.md), under a name of its own or the
# server's. On its page for deleting an account people sign in with Google and Apple as
# these clients, two of those whose tokens this server takes. An empty value given now
# removes what was set before.
load_site_settings() {
  SITE_DOMAIN=$(pick --site-domain USIR_SITE_DOMAIN)
  SITE_DOMAIN=${SITE_DOMAIN,,}
  SITE_GOOGLE_CLIENT_ID="" SITE_APPLE_CLIENT_ID=""
  [ -n "$SITE_DOMAIN" ] || return 0
  domain_name "$SITE_DOMAIN" && [ "$SITE_DOMAIN" != "$PUSH_DOMAIN" ] &&
    [ "$SITE_DOMAIN" != "$DIRECTORY_DOMAIN" ] ||
    die "--site-domain 要是一个域名，和推送网关、社群目录的域名都不同，比如 www.$DOMAIN 或者 $DOMAIN：$SITE_DOMAIN" 2
  SITE_GOOGLE_CLIENT_ID=$(pick --site-google-client-id USIR_SITE_GOOGLE_CLIENT_ID)
  SITE_APPLE_CLIENT_ID=$(pick --site-apple-client-id USIR_SITE_APPLE_CLIENT_ID)
  one_of "$SITE_GOOGLE_CLIENT_ID" "$(client_ids_of "$GOOGLE_CLIENT_IDS" GOOGLE_WEB_CLIENT_ID)" ||
    die "--site-google-client-id 要是 --google-client-ids 里的一个：$SITE_GOOGLE_CLIENT_ID" 2
  one_of "$SITE_APPLE_CLIENT_ID" "$(client_ids_of "$APPLE_CLIENT_IDS" APP_ID APPLE_SERVICES_ID)" ||
    die "--site-apple-client-id 要是 --apple-client-ids 里的一个：$SITE_APPLE_CLIENT_ID" 2
}

# one_of ID IDS: nothing, or an entry of a list with commas.
one_of() { [ -z "$1" ] || [[ $1 != *,* && ",$2," == *",$1,"* ]]; }

# ---- The machine ----------------------------------------------------------------

check_machine() {
  [ "$(id -u)" = 0 ] || die "要用 root 运行：在命令前面加上 sudo" 2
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
    "debian 12" | "debian 13" | "ubuntu 22.04" | "ubuntu 24.04" | "ubuntu 26.04") ;;
    *) warn "只在 Debian 12、13 和 Ubuntu 22.04、24.04、26.04 上测过，这台是 ${OS_ID:-未知} ${OS_VERSION}" ;;
  esac
  local tool
  for tool in curl tar ip getent base64 od sed awk flock realpath; do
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

# apt_get ARGUMENTS...: apt-get, once whatever else is installing packages is done. A
# server that has just started for the first time often updates itself for some minutes;
# apt-get would fail at once.
apt_get() {
  local output status waiting=0 deadline=$((SECONDS + APT_WAIT_S))
  while true; do
    status=0
    output=$(DEBIAN_FRONTEND=noninteractive LC_ALL=C apt-get -qq "$@" 2>&1 >/dev/null) || status=$?
    if [ "$status" = 0 ]; then
      # Such as a package source that could not be read.
      grep '^W: ' <<<"$output" >&2 || true
      return 0
    fi
    if ! grep -q '^E: Could not get lock' <<<"$output" || [ "$SECONDS" -ge "$deadline" ]; then
      printf '%s\n' "$output" >&2
      return "$status"
    fi
    if [ "$waiting" = 0 ]; then
      waiting=1
      say "这台机器上有别的程序正在安装软件（刚开机的服务器常常在更新自己），等它做完"
    fi
    sleep 5
  done
}

ensure_docker() {
  if ! command -v docker >/dev/null; then
    case $OS_ID in
      debian | ubuntu) ;;
      *) die "这个系统上不能自动安装 Docker。先装好 Docker 和它的 compose 插件，再运行本脚本" ;;
    esac
    [ -n "$OS_CODENAME" ] || die "看不出系统的版本代号，不能自动安装 Docker"
    say "从 Docker 的软件源安装 Docker"
    local failed="Docker 没有装上，原因见上面。改好后再运行一次，或者自己装好 Docker 和它的 compose 插件再运行"
    apt_get update || die "$failed"
    apt_get install -y ca-certificates curl || die "$failed"
    install -m 0755 -d /etc/apt/keyrings
    curl -fsSL "https://download.docker.com/linux/$OS_ID/gpg" -o /etc/apt/keyrings/docker.asc ||
      die "$failed"
    chmod a+r /etc/apt/keyrings/docker.asc
    cat >/etc/apt/sources.list.d/docker.sources <<EOF
Types: deb
URIs: https://download.docker.com/linux/$OS_ID
Suites: $OS_CODENAME
Components: stable
Architectures: $(dpkg --print-architecture)
Signed-By: /etc/apt/keyrings/docker.asc
EOF
    apt_get update || die "$failed"
    apt_get install -y docker-ce docker-ce-cli containerd.io docker-buildx-plugin \
      docker-compose-plugin || die "$failed"
    if [ -d /run/systemd/system ]; then
      systemctl enable --now docker >/dev/null
    fi
  fi
  docker compose version >/dev/null 2>&1 || die "缺少 Docker 的 compose 插件（docker-compose-plugin）"
  docker info >/dev/null 2>&1 || die "Docker 没有运行：systemctl enable --now docker"
  # Some systems leave that to whoever installs it, and all is well until the machine restarts.
  if [ "$(systemctl is-enabled docker 2>/dev/null)" = disabled ]; then
    warn "开机时 Docker 不会启动，机器一重启，服务器就停在那里。让它开机就启动：systemctl enable docker"
  fi
}

# age encrypts the backups (backup.sh); Debian and Ubuntu have it.
ensure_age() {
  if command -v age >/dev/null && command -v age-keygen >/dev/null; then
    return 0
  fi
  case $OS_ID in
    debian | ubuntu) ;;
    *) die "缺少 age（加密备份用）。先装好它，再运行本脚本" ;;
  esac
  say "安装 age（加密备份用）"
  { apt_get update && apt_get install -y age; } || die "age 没有装上，原因见上面。改好后再运行一次"
}

local_ipv4s() {
  ip -4 -o addr show 2>/dev/null | awk '{split($4, a, "/"); print a[1]}'
}

dns_ipv4s() {
  getent ahostsv4 "$1" 2>/dev/null | awk '{print $1}' | sort -u || true
}

dns_ipv6s() {
  getent ahostsv6 "$1" 2>/dev/null | awk '$1 !~ /^::ffff:/ {print $1}' | sort -u || true
}

# check_dns NAME IPV4S: warns when what the name resolves to (IPV4S, and its
# IPv6 addresses) is not this server.
check_dns() {
  if [ -n "$2" ] && ! grep -qx "$PUBLIC_IP" <<<"$2"; then
    warn "域名 $1 的 A 记录是 $(echo "$2" | tr '\n' ' ')，不是 $PUBLIC_IP"
  fi
  if [ "$TLS" = acme ]; then
    local address local_all
    local_all=$(ip -6 -o addr show scope global 2>/dev/null | awk '{split($4, a, "/"); print a[1]}')
    for address in $(dns_ipv6s "$1"); do
      grep -qx "$address" <<<"$local_all" ||
        warn "域名 $1 的 AAAA 记录 $address 不在这台服务器上。用 IPv6 的设备会连不上，请改正或删掉这条记录"
    done
  fi
}

# PUBLIC_IP: where clients reach the relay. RELAY_IP: the address of this host
# that traffic to it arrives at; it differs behind 1:1 NAT, as on many clouds,
# and then coturn must be told the public one (external-ip).
find_addresses() {
  local resolved name
  resolved=$(dns_ipv4s "$DOMAIN")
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
  check_dns "$DOMAIN" "$resolved"
  for name in "$PUSH_DOMAIN" "$DIRECTORY_DOMAIN" "$SITE_DOMAIN"; do
    [ -n "$name" ] && [ "$name" != "$DOMAIN" ] || continue
    resolved=$(dns_ipv4s "$name")
    [ -n "$resolved" ] || [ "$TLS" != acme ] ||
      die "域名 $name 还没有 A 记录。先把它也解析到 $PUBLIC_IP，等几分钟再运行"
    check_dns "$name" "$resolved"
  done
  NAT=0
  if [[ $PUBLIC_IP == 127.* ]] || grep -qx "$PUBLIC_IP" <<<"$(local_ipv4s)"; then
    RELAY_IP=$PUBLIC_IP
  else
    RELAY_IP=$(ip -4 route get "$PUBLIC_IP" 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p')
    [ -n "$RELAY_IP" ] || die "找不到这台服务器对外的网卡地址"
    NAT=1
    say "公网地址按 $PUBLIC_IP，它不在本机的网卡上，很多云服务器是这样（1:1 NAT）。它不是这台服务器的地址的话，按 Ctrl+C 停下，先改正域名的 A 记录"
  fi
}

# port_taken PROTOCOL PORT: whether a program listens there. Prints "、TCP 80（nginx）".
port_taken() {
  local protocol=$1 port=$2 found program
  found=$(ss -Hlnp "--$protocol" 2>/dev/null | awk -v end="[:.]$port\$" '$4 ~ end') || true
  [ -n "$found" ] || return 1
  program=$(sed -n 's/.*users:(("\([^"]*\)".*/\1/p' <<<"$found" | sort -u | head -n 3 | paste -sd ' ')
  printf '、%s %s%s' "${protocol^^}" "$port" "${program:+（$program）}"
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
  local ours=(docker ps -q --filter label=com.docker.compose.project=usir)
  local port taken="" tcp="" udp=""
  # Our own containers hold them while they run.
  if [ -z "$("${ours[@]}")" ]; then tcp=$TCP_PORTS udp=$UDP_PORTS; fi
  if [ -n "$PUSH_DOMAIN" ] &&
    [ -z "$("${ours[@]}" --filter label=com.docker.compose.service=push)" ]; then
    tcp+=" $PUSH_PORT"
  fi
  if [ -n "$DIRECTORY_DOMAIN" ] &&
    [ -z "$("${ours[@]}" --filter label=com.docker.compose.service=directory)" ]; then
    tcp+=" $DIRECTORY_PORT"
  fi
  [ -n "$tcp" ] || return 0
  if ! command -v ss >/dev/null; then
    warn "没有 ss 命令，跳过端口检查"
    return 0
  fi
  for port in $tcp; do taken+=$(port_taken tcp "$port") || true; done
  for port in $udp; do taken+=$(port_taken udp "$port") || true; done
  [ -z "$taken" ] ||
    die "这些端口已经被别的程序占用：${taken#、}。U社 服务器要独占它们：停掉占用的程序（systemctl disable --now <名字>）再运行，或者换一台机器"
}

# ---- Files under HOME_DIR ---------------------------------------------------------

prepare_home() {
  install -d -m 0755 "$HOME_DIR" "$HOME_DIR/config" "$HOME_DIR/bin" "$HOME_DIR/data"
  install -d -m 0700 "$HOME_DIR/secrets" "$HOME_DIR/data/caddy" "$HOME_DIR/data/caddy-config" "$HOME_DIR/backups"
  install -d -m 0700 -o "$SYNAPSE_UID" -g "$SYNAPSE_UID" "$HOME_DIR/secrets/synapse" "$HOME_DIR/data/synapse"
  install -d -m 0700 -o "$POSTGRES_UID" -g "$POSTGRES_UID" "$HOME_DIR/data/postgres"
  if [ -n "$PUSH_DOMAIN" ]; then
    install -d -m 0700 -o "$PUSH_UID" -g "$PUSH_UID" "$HOME_DIR/secrets/push"
  fi
  if [ -n "$DIRECTORY_DOMAIN" ]; then
    install -d -m 0700 -o "$POSTGRES_UID" -g "$POSTGRES_UID" "$HOME_DIR/data/directory-db"
  fi
  # Empty without a website: compose.yaml shows it to the ingress proxy on every server.
  install -d -m 0755 "$HOME_DIR/data/site" "$HOME_DIR/data/site/www"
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

# renewable_secret FILE GENERATOR UID GID: like ensure_secret, for a secret that
# only the containers of this server share, so that --new-secrets can put a new
# one in its place.
renewable_secret() {
  if [ "$NEW_SECRETS" = 1 ]; then rm -f "$1"; fi
  ensure_secret "$@"
}

# put_secret FILE UID: standard input becomes FILE, which only UID can read.
put_secret() {
  (umask 077 && cat >"$1.new")
  chown "$2:$2" "$1.new"
  chmod 0400 "$1.new"
  mv "$1.new" "$1"
}

# What ensure_secret makes here stays also with --new-secrets: PostgreSQL has the
# password of the day it was set up (and listens on this machine only), and
# with other keys the hashes and the reports of before are lost.
ensure_secrets() {
  local s=$HOME_DIR/secrets synapse=$HOME_DIR/secrets/synapse u=$SYNAPSE_UID
  ensure_secret "$s/postgres_password" new_hex "$POSTGRES_UID" "$POSTGRES_UID" "$HOME_DIR/data/postgres"
  # Email addresses and phone numbers are kept only as hashes keyed with it.
  ensure_secret "$synapse/identity_key" new_base64_key "$u" "$u" "$HOME_DIR/data/synapse"
  renewable_secret "$synapse/admin_link_key" new_base64_key "$u" "$u"
  # The content a report was checked against is sealed with this key (WP10's
  # governance): with another key the earlier reports cannot be opened. Servers
  # installed before it existed get one now; once made (USIR_EVIDENCE_KEY in
  # .env), losing it is an error, like the identity key.
  if [ "$(stored USIR_EVIDENCE_KEY)" = 1 ] && [ ! -s "$synapse/evidence_key" ]; then
    die "$synapse/evidence_key 不见了。请从备份里恢复它再运行：换一个新的，以前的举报内容就打不开了。确实找不回来时，从 $HOME_DIR/.env 删掉 USIR_EVIDENCE_KEY 这一行再运行，会生成一个新的"
  fi
  ensure_secret "$synapse/evidence_key" new_base64_key "$u" "$u"
  renewable_secret "$synapse/turn_secret" new_token "$u" "$u"
  # The daily traffic cap (ADR 0011): coturn's password for its statistics, and
  # the module's passwords for the statistics and for coturn's command line.
  # Servers installed before the cap existed get them now.
  renewable_secret "$s/turn_stats_coturn_password" new_token 0 0
  renewable_secret "$synapse/turn_stats_password" new_token "$u" "$u"
  renewable_secret "$synapse/turn_cli_password" new_token "$u" "$u"
  renewable_secret "$synapse/macaroon_secret_key" new_token "$u" "$u"
  renewable_secret "$synapse/form_secret" new_token "$u" "$u"
  # libpq's password file: Synapse's config names it instead of the password.
  printf '127.0.0.1:5432:synapse:synapse:%s\n' "$(cat "$s/postgres_password")" |
    put_secret "$synapse/pgpass" "$u"
  if [ -n "$SMTP_PASSWORD_FILE" ]; then
    head -n 1 "$SMTP_PASSWORD_FILE" | put_secret "$synapse/smtp_password" "$u"
  fi
  if [ -z "$SMTP_USER" ]; then
    rm -f "$synapse/smtp_password"
  fi
  if [ -n "$SMS_TOKEN_FILE" ]; then
    head -n 1 "$SMS_TOKEN_FILE" | put_secret "$synapse/sms_token" "$u"
  elif [ "$SMS_URL" != "$(stored USIR_SMS_URL)" ]; then
    # Another gateway, or none any more, never gets the token of the one before.
    rm -f "$synapse/sms_token"
  fi
  # For bin/backup, which runs as root: no container of the server sees it.
  if [ -n "$BACKUP_COPY_SECRET_FILE" ]; then
    head -n 1 "$BACKUP_COPY_SECRET_FILE" | put_secret "$s/backup_copy_secret" 0
  elif [ -z "$BACKUP_COPY_URL" ]; then
    rm -f "$s/backup_copy_secret"
  fi
  # Signs what the backend shows the directory's admin API (WP10's governance).
  # The directory's configuration names its public half: kept when the option
  # goes away and comes back. A new one goes into the configuration of the directory on
  # this server by itself (write_directory_config), into another's by hand (summary).
  if [ "$DIRECTORY_ADMIN" = yes ]; then
    renewable_secret "$synapse/directory_assertion_key" new_base64_key "$u" "$u"
  fi
  ensure_push_secrets
}

new_vapid_key() { openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 2>/dev/null; }

# The push gateway's keys, for its container only. The VAPID key is its own: it
# signs what goes to the push services of UnifiedPush, and every phone has its
# subscription tied to the public half, which is in the app. So it is made once
# (USIR_PUSH_VAPID_KEY in .env), and stays when the gateway goes; the keys of
# Google and Apple do not.
PUSH_VAPID_KEY=""

ensure_push_secrets() {
  local dir=$HOME_DIR/secrets/push u=$PUSH_UID
  local vapid=$dir/vapid_private_key.pem fcm=$dir/fcm_service_account.json apns=$dir/apns_key.p8
  PUSH_VAPID_KEY=$(stored USIR_PUSH_VAPID_KEY)
  if [ -n "$PUSH_DOMAIN" ]; then
    if [ "$PUSH_VAPID_KEY" = 1 ] && [ ! -s "$vapid" ]; then
      die "$vapid 不见了。请从备份里恢复它再运行：换一个新的，所有用 UnifiedPush 的手机都收不到推送，要等 App 换上新的公钥。确实找不回来时，从 $HOME_DIR/.env 删掉 USIR_PUSH_VAPID_KEY 这一行再运行，会生成一个新的"
    fi
    ensure_secret "$vapid" new_vapid_key "$u" "$u"
    PUSH_VAPID_KEY=1
    if [ -n "$APNS_KEY_FILE" ]; then put_secret "$apns" "$u" <"$APNS_KEY_FILE"; fi
  fi
  # Firebase is gone (ADR 0027); drop a key an older version may have stored.
  rm -f "$fcm"
  if [ "$HAS_APNS" = 0 ]; then rm -f "$apns"; fi
}

# The public half of the VAPID key as the app wants it (RFC 8292): the point on
# the curve, uncompressed, in base64url without padding.
vapid_public_key() {
  openssl pkey -in "$HOME_DIR/secrets/push/vapid_private_key.pem" -pubout -outform DER |
    tail -c 65 | base64 -w0 | tr '+/' '-_' | tr -d '='
}

# The backup key (age). Backups are encrypted to its public half,
# backup_recipient, which is all that making one needs; the key decrypts them
# and is never in a backup. Made once, like the other secrets, and noted in
# .env (USIR_BACKUP_KEY). An operator may keep the key elsewhere and delete it
# here: backups go on with the public half. With both halves gone the script
# stops instead of making a new key that nobody has kept anywhere else.
#
# --new-secrets makes another. The old one stays next to it under a name that
# backup.sh leaves out too: it still opens the backups made so far.
NEW_BACKUP_KEY=0
OLD_BACKUP_KEY=""

ensure_backup_key() {
  local key=$HOME_DIR/secrets/backup_key recipient=$HOME_DIR/secrets/backup_recipient
  if [ "$NEW_SECRETS" = 1 ]; then
    if [ -e "$key" ]; then
      OLD_BACKUP_KEY=$key.old-$(date -u +%Y%m%dT%H%M%SZ)
      mv "$key" "$OLD_BACKUP_KEY"
    fi
    rm -f "$recipient"
  fi
  if [ ! -s "$recipient" ]; then
    if [ ! -s "$key" ]; then
      if [ "$(stored USIR_BACKUP_KEY)" = 1 ] && [ "$NEW_SECRETS" = 0 ]; then
        die "$recipient 不见了，备份的密钥也不在这台机器上。用另外存的那份密钥把它放回去（age-keygen -y <备份的密钥> >$recipient）再运行；确实找不回来时，从 $HOME_DIR/.env 删掉 USIR_BACKUP_KEY 这一行再运行，会生成新的密钥，以前的备份只有旧的密钥解得开"
      fi
      rm -f "$key.new"
      (umask 077 && age-keygen -o "$key.new" 2>/dev/null && mv "$key.new" "$key") ||
        die "备份的密钥没有生成（age-keygen -o $key.new 失败）"
      NEW_BACKUP_KEY=1
    fi
    (umask 077 && age-keygen -y "$key" >"$recipient.new") ||
      die "从 $key 算不出备份的公钥：它不是 age 的密钥文件"
    mv "$recipient.new" "$recipient"
  fi
  if [ -e "$key" ]; then
    chown 0:0 "$key"
    chmod 0400 "$key"
  fi
  chown 0:0 "$recipient"
  chmod 0400 "$recipient"
}

UPGRADE_BACKUP=""
UPGRADE_FROM=""
UPGRADE_CAN_RESTORE=0

# Before an upgrade, the server as it is: when this version differs from the
# one installed (or either is not a clean commit). Rerunning the same version,
# say to change an option, makes none. A backup that fails stops the upgrade
# before anything of the running server changes.
backup_before_upgrade() {
  [ "$NO_BACKUP" = 0 ] && [ -z "$RESTORE_FILE" ] || return 0
  [ -n "$(stored USIR_DOMAIN)" ] && [ -n "$(ls -A "$HOME_DIR/data/postgres" 2>/dev/null)" ] || return 0
  local revision installed from dir name
  revision=$(source_revision)
  installed=$(stored USIR_REVISION)
  if [ "$revision" = "$installed" ] && [[ $revision =~ ^[0-9a-f]{40}$ ]]; then
    return 0
  fi
  dir=$HOME_DIR/backups/before-upgrade
  from=${installed:-未知}
  say "版本变了（${from:0:12} → ${revision:0:12}），升级前先备份（不要就加 --no-backup）"
  bash "$here/backup.sh" --home "$HOME_DIR" --to "$dir" --keep 2 >/dev/null ||
    die "升级前的备份没有做成（见上面），没有升级。改好后再运行，或者自己备份之后加 --no-backup 运行"
  name=$(find "$dir" -maxdepth 1 -type f -name 'usir-backup-*.tar.age' -printf '%f\n' 2>/dev/null |
    sort | tail -n 1) || true
  [ -n "$name" ] || die "升级前的备份不在 $dir 里，没有升级"
  UPGRADE_BACKUP=$dir/$name
  UPGRADE_FROM=$installed
  # The version installed so far can restore this backup, made by this version,
  # if it put backup.sh into bin/ and reads the same format (in backup.sh: FORMAT,
  # FORMAT_OFFICIAL for a server with the community directory or the website).
  local format line=FORMAT
  if [ -n "$(stored USIR_DIRECTORY_DOMAIN)$(stored USIR_SITE_DOMAIN)" ]; then
    line=FORMAT_OFFICIAL
  fi
  format=$(grep -m 1 "^$line=" "$here/backup.sh" || true)
  if [ -x "$HOME_DIR/bin/backup" ] && [ -n "$format" ] &&
    [ "$(grep -m 1 "^$line=" "$HOME_DIR/bin/backup" || true)" = "$format" ]; then
    UPGRADE_CAN_RESTORE=1
  fi
  say "升级前的备份：$UPGRADE_BACKUP"
}

# How to go back after a failed upgrade: the backup made before it, restored
# with the version before when that version can restore. The script to run is the
# one this upgrade has put into bin/ (copy_files), at its place after the move.
rollback_hint() {
  [ -n "$UPGRADE_BACKUP" ] || return 0
  local moved key="<另外存的备份密钥>"
  moved=$HOME_DIR.failed-$(date -u +%Y%m%dT%H%M%SZ)
  if [ -s "$HOME_DIR/secrets/backup_key" ]; then key=$moved/secrets/backup_key; fi
  {
    echo
    echo "要回到升级前的版本：先把这次的安装移开，再用升级前的备份恢复"
    echo "  (cd $HOME_DIR && docker compose down) && mv $HOME_DIR $moved"
    echo "  sudo $moved/bin/upgrade --restore ${UPGRADE_BACKUP/#$HOME_DIR/$moved} \\"
    if [ "$UPGRADE_CAN_RESTORE" = 1 ] && [[ $UPGRADE_FROM =~ ^[0-9a-f]{40}$ ]]; then
      echo "    --backup-key $key --home $HOME_DIR --ref $UPGRADE_FROM"
      echo "  运行时会提示这一版没有签名，不要紧：装回来的就是升级前的那个提交，编号是这台服务器自己记下的"
    else
      echo "    --backup-key $key --home $HOME_DIR"
      echo "  升级前的版本还不会从备份恢复、读不了这个版本做的备份，或者不是一个提交，不能用 --ref 装回来：这样恢复的是升级前的数据，用的是最新的版本"
    fi
  } >&2
}

RESTORE_DIR=""
RESTORED=""
# Written into --home by unpack_backup before anything else of a restore, and
# removed by restore_database once the database is back: while it is there, the
# restore stopped half way.
RESTORE_MARK=.restore-unfinished
# What a restore takes from the backup's .env: what write_env writes, but the
# old machine's addresses (USIR_PUBLIC_IP, USIR_RELAY_IP), found again here,
# and the images and version (USIR_SYNAPSE_IMAGE, USIR_DIRECTORY_IMAGE, USIR_SITE_IMAGE,
# USIR_REVISION), which this run builds and writes anew: until write_env, a docker compose
# run by hand in the home finds no image to start, rather than one the backup names.
RESTORED_SETTINGS="DOMAIN TLS SMTP_HOST SMTP_PORT SMTP_SECURITY SMTP_USER MAIL_FROM OPERATOR_EMAIL BACKUP_DAILY BACKUP_KEEP BACKUP_COPY_URL BACKUP_COPY_KEY_ID BACKUP_COPY_KEEP BACKUP_COPY_REGION UPDATE_CHECK DELAYED_EVENTS ADMIN_FROM GOOGLE_CLIENT_IDS APPLE_CLIENT_IDS SMS_URL SMS_SIGNATURE DIRECTORY_URL DIRECTORY_DOMAIN DIRECTORY_ADMIN SITE_DOMAIN SITE_GOOGLE_CLIENT_ID SITE_APPLE_CLIENT_ID PUSH_DOMAIN PUSH_APP_ID PUSH_ENDPOINTS PUSH_CONTACT PUSH_APNS_KEY_ID PUSH_APNS_TEAM_ID PUSH_VAPID_KEY EVIDENCE_KEY BACKUP_KEY"

# --restore goes into an empty --home only (a new disk's lost+found aside), or
# into one that a restore left half done, which clear_unfinished_restore then
# clears: the backup and its key must not be inside it. Only the mark counts,
# never a directory that happens to be named .restore.
check_restore_target() {
  [[ $HOME_DIR =~ ^/[A-Za-z0-9._/-]+$ ]] || die "--home 要写成绝对路径，只用字母、数字和 ._/-" 2
  local home file
  home=$(realpath -m -- "$HOME_DIR")
  for file in "$RESTORE_FILE" "$BACKUP_KEY"; do
    case $file in
      "$home"/*) die "恢复用的文件不能放在要恢复到的 $HOME_DIR 里：$file" 2 ;;
    esac
  done
  [ ! -e "$HOME_DIR" ] || [ -d "$HOME_DIR" ] || die "$HOME_DIR 不是一个目录" 2
  # "$HOME_DIR/": a --home that is a link to a directory is that directory.
  if [ ! -e "$HOME_DIR/$RESTORE_MARK" ] && [ -e "$HOME_DIR" ] &&
    [ -n "$(find "$HOME_DIR/" -mindepth 1 -maxdepth 1 ! -name lost+found -print -quit)" ]; then
    die "$HOME_DIR 不是空的。恢复只写到空的安装目录里：原来的服务器先停下、移走（cd $HOME_DIR && docker compose down，再把目录改名），或者用 --home 给另一个目录" 2
  fi
}

# What a restore that stopped half way left (RESTORE_MARK: the database is not
# back yet, nothing has run on the restored files) goes, to do it again from the
# start. After check_other_install only: the compose project is always "usir",
# so this `down` would also take down the containers of a server in another
# directory, say the old one, started again after the restore had failed.
clear_unfinished_restore() {
  [ -e "$HOME_DIR/$RESTORE_MARK" ] || return 0
  say "上次的恢复没有做完：先清掉它写下的东西，从头再来"
  if [ -f "$HOME_DIR/compose.yaml" ]; then
    compose down -v >/dev/null 2>&1 || true
  fi
  find "$HOME_DIR/" -mindepth 1 -maxdepth 1 ! -name lost+found -exec rm -rf {} +
}

# A run without --restore must not go on from a restore that stopped half way.
refuse_half_done_restore() {
  [ ! -e "$HOME_DIR/$RESTORE_MARK" ] ||
    die "上次从备份恢复没有做完：用同样的 --restore 和 --backup-key 再运行一次，会从头再来" 2
}

# The backup's files, checked and unpacked by backup.sh (also: MANIFEST and
# .env name the same server, its signing key is there, odd owners and modes
# are tamed), moved into place. The databases stay in .restore until
# restore_database. The backup's server name is the server's for good (it is
# part of every account ID). Of .env only RESTORED_SETTINGS come along, in the
# form write_env writes them, in a new file: nothing else a backup's .env says
# reaches docker compose, and its mode neither.
unpack_backup() {
  if [ -n "$(docker ps -q --filter label=com.docker.compose.project=usir)" ]; then
    die "这台机器上的 U社 服务器还在运行。先停下它：在它的目录里 docker compose down"
  fi
  install -d -m 0755 "$HOME_DIR"
  : >"$HOME_DIR/$RESTORE_MARK"
  RESTORE_DIR=$HOME_DIR/.restore
  install -d -m 0700 "$RESTORE_DIR"
  # --home: .restore is checked as a directory of this install (safe_dir).
  bash "$here/backup.sh" --unpack "$RESTORE_FILE" --key "$BACKUP_KEY" --into "$RESTORE_DIR" \
    --home "$HOME_DIR" ||
    die "备份没有解开（见上面）。换对的密钥或者另一个备份，用 --restore 再运行一次"
  RESTORED=$(cat "$RESTORE_DIR/MANIFEST")
  local domain asked=${ARG[--domain]:-} part dir
  domain=$(sed -n 's/^domain=//p' <<<"$RESTORED" | head -n 1)
  if [ -n "$asked" ] && [ "${asked,,}" != "$domain" ]; then
    die "备份是 $domain 的，不是 $asked：服务器名不能改" 2
  fi
  # -a: a NUL byte must not turn the file into "binary" and its lines into nothing.
  grep -a -E "^USIR_(${RESTORED_SETTINGS// /|})='[^']*'\$" "$RESTORE_DIR/.env" >"$HOME_DIR/.env.new" || true
  chmod 0644 "$HOME_DIR/.env.new"
  mv "$HOME_DIR/.env.new" "$HOME_DIR/.env"
  rm -f "$RESTORE_DIR/.env"
  mv "$RESTORE_DIR/secrets" "$HOME_DIR/secrets"
  install -d -m 0755 "$HOME_DIR/data"
  for part in synapse caddy site; do
    if [ -d "$RESTORE_DIR/data/$part" ]; then
      mv "$RESTORE_DIR/data/$part" "$HOME_DIR/data/$part"
    fi
  done
  # Whatever the backup said, as prepare_home has them: root's alone, and
  # data/synapse Synapse's alone, also while a restore stops half way.
  for dir in "$HOME_DIR/secrets" "$HOME_DIR/data/caddy"; do
    if [ -d "$dir" ]; then
      chown 0:0 "$dir"
      chmod 0700 "$dir"
    fi
  done
  if [ -d "$HOME_DIR/data/synapse" ]; then
    chown "$SYNAPSE_UID:$SYNAPSE_UID" "$HOME_DIR/data/synapse"
    chmod 0700 "$HOME_DIR/data/synapse"
  fi
  # No first install: the invite codes handed out are in the database.
  rm -f "$RESTORE_DIR/.first-invites-issued"
  touch "$HOME_DIR/.first-invites-issued"
  # The key that opened this backup opens the next ones too.
  install -m 0400 "$BACKUP_KEY" "$HOME_DIR/secrets/backup_key"
  chown 0:0 "$HOME_DIR/secrets/backup_key"
  (umask 077 && age-keygen -y "$BACKUP_KEY" >"$HOME_DIR/secrets/backup_recipient")
}

# Into the empty database PostgreSQL makes on its first start, before Synapse
# can make one of its own, in one transaction: a failure leaves it empty.
# after-restore.sql then prepares it for the devices that come back, or with
# --logout-all logout-all.sql makes each of them log in again first. A dump has
# no planner statistics, so ANALYZE runs once afterwards. The community
# directory's database comes back the same way. The mark goes last: should this stop
# in between, the rerun starts over, which is safe as long as Synapse has not run.
restore_database() {
  say "恢复数据库"
  compose up -d --wait --wait-timeout 300 db >/dev/null ||
    die "数据库没有启动：cd $HOME_DIR && docker compose logs db"
  if ! compose exec -T db pg_restore -U synapse -d synapse --exit-on-error --single-transaction \
    <"$RESTORE_DIR/db.dump"; then
    die "数据库没有恢复（见上面 pg_restore 的输出）。用同样的选项再运行一次会从头再来"
  fi
  compose exec -T db psql -U synapse -d synapse --quiet --no-psqlrc --set ON_ERROR_STOP=1 \
    <"$here/postgres/after-restore.sql" >/dev/null ||
    die "恢复的数据库没有准备好（见上面 psql 的输出）。用同样的选项再运行一次会从头再来"
  if [ "$LOGOUT_ALL" = 1 ]; then
    say "让所有设备重新登录"
    compose exec -T db psql -U synapse -d synapse --quiet --no-psqlrc --single-transaction \
      --set ON_ERROR_STOP=1 <"$here/logout-all.sql" >/dev/null ||
      die "备份里的令牌没有作废（见上面 psql 的输出）。用同样的选项再运行一次会从头再来"
  fi
  compose exec -T db vacuumdb -U synapse -d synapse --analyze-only --quiet >/dev/null ||
    warn "恢复后的 ANALYZE 没有做完。不影响使用，PostgreSQL 会自己补上"
  restore_directory
  rm -rf "$RESTORE_DIR"
  rm -f "$HOME_DIR/$RESTORE_MARK"
  RESTORE_DIR=""
}

# The community directory's, where the backup has one and this server is to have one.
restore_directory() {
  [ -f "$RESTORE_DIR/directory.dump" ] || return 0
  if [ -z "$DIRECTORY_DOMAIN" ]; then
    warn "备份里社群目录的数据没有恢复，因为这台服务器上不装目录（--directory-domain \"\"）"
    return 0
  fi
  say "恢复社群目录的数据库"
  compose up -d --wait --wait-timeout 300 directory-db >/dev/null ||
    die "目录的数据库没有启动：cd $HOME_DIR && docker compose logs directory-db"
  if ! compose exec -T directory-db pg_restore -U postgres -d directory --exit-on-error \
    --single-transaction <"$RESTORE_DIR/directory.dump"; then
    die "目录的数据库没有恢复（见上面 pg_restore 的输出）。用同样的选项再运行一次会从头再来"
  fi
  compose exec -T directory-db vacuumdb -U postgres -d directory --analyze-only --quiet >/dev/null ||
    warn "目录恢复后的 ANALYZE 没有做完。不影响使用，PostgreSQL 会自己补上"
}

copy_files() {
  install -m 0644 "$here/compose.yaml" "$HOME_DIR/compose.yaml"
  install -m 0644 "$root/server/deploy/dev/synapse/baseline.yaml" "$HOME_DIR/config/baseline.yaml"
  install -m 0644 "$here/synapse/production.yaml" "$HOME_DIR/config/production.yaml"
  install -m 0644 "$here/synapse/log.config" "$HOME_DIR/config/log.config"
  install -m 0644 "$here/ingress/Caddyfile" "$HOME_DIR/config/Caddyfile"
  install -m 0644 "$here/port443/haproxy.cfg" "$HOME_DIR/config/haproxy.cfg"
  install -m 0644 "$here/port443/start.sh" "$HOME_DIR/config/haproxy.sh"
  install -m 0644 "$here/postgres/pg_hba.conf" "$HOME_DIR/config/pg_hba.conf"
  install -m 0755 "$here/selfcheck.sh" "$HOME_DIR/bin/selfcheck"
  install -m 0644 "$here/selfcheck.py" "$HOME_DIR/bin/selfcheck.py"
  install -m 0755 "$here/restart-crashed.sh" "$HOME_DIR/bin/restart-crashed"
  install -m 0755 "$here/backup.sh" "$HOME_DIR/bin/backup"
  install -m 0644 "$here/copy_backup.py" "$HOME_DIR/bin/copy_backup.py"
  install -m 0755 "$here/logout-all.sh" "$HOME_DIR/bin/logout-all"
  install -m 0644 "$here/logout-all.sql" "$HOME_DIR/bin/logout-all.sql"
  install -m 0755 "$here/publish-site.sh" "$HOME_DIR/bin/publish-site"
  # The very script that installed this server, kept as bin/upgrade so `usir-admin upgrade`
  # can fetch and verify a newer signed release with the keys baked into it, then run that
  # release's installer (ADR 0022, item 4).
  install -m 0755 "$here/install.sh" "$HOME_DIR/bin/upgrade"
}

# The keys this server signed with before --new-secrets, one a line, public
# halves only: "ed25519:<version> <key> <when it ended, in ms>". Whoever checks
# an event signed with one asks this server for it. The file is among the
# secrets so that only root writes it and every backup has it.
#
# old_signing_keys: these lines as Synapse's configuration wants them.
old_signing_keys() {
  local file=$HOME_DIR/secrets/old_signing_keys id key ended
  [ -s "$file" ] || return 0
  printf '\n\n%s\n%s\n' "# The keys before install.sh --new-secrets, for what was signed with them." \
    "old_signing_keys:"
  while read -r id key ended; do
    [[ "$id $key $ended" =~ ^ed25519:[A-Za-z0-9_]+\ [A-Za-z0-9+/]{43}\ [0-9]{13}$ ]] ||
      die "$file 里有一行不是以前的签名公钥"
    printf '  "%s": {key: "%s", expired_ts: %s}\n' "$id" "$key" "$ended"
  done <"$file"
}

# signing_key_public FILE: the public half of Synapse's signing key, a line
# "ed25519 <version> <seed>" in base64 without padding, as "ed25519:<version> <key>".
signing_key_public() {
  local algorithm version seed public
  read -r algorithm version seed <"$1" || true
  [[ "$algorithm $version $seed" =~ ^ed25519\ [A-Za-z0-9_]+\ [A-Za-z0-9+/]{43}$ ]] || return 1
  # openssl reads the seed in PKCS #8 (RFC 8410) and ends its output with the key.
  public=$({
    printf '\x30\x2e\x02\x01\x00\x30\x05\x06\x03\x2b\x65\x70\x04\x22\x04\x20'
    base64 -d <<<"$seed="
  } | openssl pkey -inform DER -pubout -outform DER | tail -c 32 | base64 -w0 | tr -d '=') || return 1
  [[ $public =~ ^[A-Za-z0-9+/]{43}$ ]] || return 1
  printf '%s:%s %s\n' "$algorithm" "$version" "$public"
}

# renew_identity: --new-secrets, what this server shows to others: the key it
# signs with towards other servers, and its certificates. Synapse and the
# ingress proxy make new ones when they start without. Both stop first: what
# Synapse signs after the time written down here would not count.
renew_identity() {
  [ "$NEW_SECRETS" = 1 ] || return 0
  local key=$HOME_DIR/data/synapse/$DOMAIN.signing.key public=""
  if [ -s "$key" ]; then
    public=$(signing_key_public "$key") || die "读不出这台服务器的签名密钥 $key，签名密钥和证书没有换"
  fi
  say "换掉签名密钥和证书"
  compose stop synapse ingress >/dev/null 2>&1 ||
    die "Synapse 和入口代理停不下来：cd $HOME_DIR && docker compose ps。签名密钥和证书没有换"
  if [ -n "$public" ]; then
    (umask 077 && printf '%s %s\n' "$public" "$(date +%s%3N)" >>"$HOME_DIR/secrets/old_signing_keys")
    write_server_yaml
    rm -f "$key"
  fi
  find "$HOME_DIR/data/caddy" -mindepth 1 -delete
}

# The address the daily update check (and bin/selfcheck) reads: the signed release manifest
# once the project has release keys, the unsigned release.json before that (ADR 0022).
update_url() {
  local path=$RELEASE_FILE
  [ "${#RELEASE_KEYS[@]}" -eq 0 ] || path=server/deploy/signed-release.json
  printf 'https://raw.githubusercontent.com/%s/%s/%s' "$REPOSITORY" "$DEFAULT_REF" "$path"
}

write_server_yaml() {
  local email="" operator="" sms="" google="" apple="" directory="" directory_admin="" updates=""
  local old_keys delayed="" names="\"$DOMAIN\"" name ids copies=""
  local file=$HOME_DIR/config/server.yaml
  old_keys=$(old_signing_keys)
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
  if [ -n "$OPERATOR_EMAIL" ]; then
    operator="
        # Whom this server writes to: a security update is out, new reports are waiting,
        # the disk is filling up.
        operator_email: \"$OPERATOR_EMAIL\""
  fi
  if [ -n "$SMS_URL" ]; then
    sms="
        # Verification codes by SMS: the text goes to this gateway.
        sms:
          provider: webhook
          url: \"$SMS_URL\"
          signature: \"$SMS_SIGNATURE\""
    if [ -s "$HOME_DIR/secrets/synapse/sms_token" ]; then
      sms+="
          token_path: /run/usir/sms_token"
    fi
  fi
  if [ -n "$GOOGLE_CLIENT_IDS" ]; then
    ids=$(client_ids_of "$GOOGLE_CLIENT_IDS" GOOGLE_WEB_CLIENT_ID)
    google="
        # The audiences of the identity tokens accepted, the app's and the website's.
        google:
          client_ids: [\"${ids//,/\", \"}\"]"
  fi
  if [ -n "$APPLE_CLIENT_IDS" ]; then
    ids=$(client_ids_of "$APPLE_CLIENT_IDS" APP_ID APPLE_SERVICES_ID)
    apple="
        apple:
          client_ids: [\"${ids//,/\", \"}\"]"
  fi
  if [ "$UPDATE_CHECK" = yes ]; then
    updates="
        # Once a day: is there a newer version? One GET, which says nothing about this
        # server (install.sh --update-check no turns it off).
        updates:
          url: \"$(update_url)\""
  fi
  if [ -n "$DIRECTORY_URL" ]; then
    directory="
      # The community directory: searches and listings go through it.
      directory:
        url: \"$DIRECTORY_URL\""
  fi
  if [ "$DIRECTORY_ADMIN" = yes ]; then
    directory_admin="
        # Signs what the backend shows the directory's admin API.
        directory_assertion_key_path: /run/usir/directory_assertion_key"
  fi
  for name in "$PUSH_DOMAIN" "$DIRECTORY_DOMAIN" "$SITE_DOMAIN"; do
    # The website may have the server's own name.
    if [ -n "$name" ] && [ "$name" != "$DOMAIN" ]; then names+=", \"$name\""; fi
  done
  if [ -n "$BACKUP_COPY_URL" ]; then
    copies="
        # And bin/backup stores each backup in the cloud too (--backup-copy-url): when the
        # newest there is some days old.
        backup_copies: true"
  fi
  if [ -n "$DELAYED_EVENTS" ]; then
    delayed="
# Scheduled sending (MSC4140): a key identity can ask the server to send an event
# up to this far ahead. Only for a test server that runs the push-arrival
# measurement (install.sh --delayed-events); a production server does not need it
# and the app never uses it there.
max_event_delay_duration: \"$DELAYED_EVENTS\""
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
form_secret_path: /run/usir/form_secret$old_keys$delayed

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
        admin_link_key_path: /run/usir/admin_link_key$email$operator$sms$google$apple$updates
      # Temporary credentials for this server's coturn (shared secret), and each
      # account's daily traffic cap: coturn's reports come through its
      # statistics, sessions over the cap end through its command line
      # (usir-admin config set relay.daily_mib=<MiB>).
      relay:
        turn_shared_secret_path: /run/usir/turn_secret
        uris:
          - "turn:$DOMAIN:3478?transport=udp"
          - "turn:$DOMAIN:3478?transport=tcp"
          # For networks that let nothing out but the ports of the web.
          - "turn:$DOMAIN:443?transport=tcp"
        traffic:
          stats: {port: 6390, password_path: /run/usir/turn_stats_password}
          cli: {port: 5766, password_path: /run/usir/turn_cli_password}
      # The pages of the backend at https://$DOMAIN/admin/, built into the image.
      # Log in with a link from usir-admin link --name <who>.
      governance:
        admin_ui_dir: /usr/local/share/usir/admin
        # Watch this machine: the backend's overview and a letter to the operator say when
        # its disk is filling up, bin/backup made no backup for days, or the ingress proxy
        # did not renew the certificate of one of these names.
        watch_host: [$names]$copies
        # Seals the content of checked reports, which the backend opens.
        evidence_key_path: /run/usir/evidence_key$directory_admin$directory
EOF
  mv "$file.new" "$file"
}

# The push gateway's site for the ingress proxy and its own configuration.
# Without a gateway the site is empty, and compose.yaml does not start one
# (COMPOSE_PROFILES in .env).
write_push_config() {
  local site=$HOME_DIR/config/push.caddy file=$HOME_DIR/config/push.yaml
  local log=$HOME_DIR/config/usir_push_log.py urgency=$HOME_DIR/config/usir_push_urgency.py
  local roots=$HOME_DIR/config/push-certs/ca-certificates.crt
  if [ -z "$PUSH_DOMAIN" ]; then
    echo "# No push gateway on this server (install.sh --push-domain)." >"$site.new"
    mv "$site.new" "$site"
    rm -f "$file" "$log" "$urgency"
    rm -rf "${roots%/*}"
    return
  fi
  # The root certificates in Sygnal's image are as old as the image, which seldom changes. The
  # gateway gets those of the server's own, which come with every version of Synapse (issue
  # 828; compose.yaml puts them in place).
  install -d -m 0755 "${roots%/*}"
  docker run --rm --network none --read-only --cap-drop ALL \
    --security-opt no-new-privileges:true --user "$SYNAPSE_UID:$SYNAPSE_UID" \
    --entrypoint cat "$IMAGE" /etc/ssl/certs/ca-certificates.crt >"$roots.new" || true
  grep -q '^-----BEGIN CERTIFICATE-----$' "$roots.new" ||
    die "Synapse 的镜像里没有取到根证书，推送网关要用它们。看上面的错误，改好后再运行一次"
  mv "$roots.new" "$roots"
  install -m 0644 "$here/ingress/push.caddy" "$site"
  install -m 0644 "$here/push/usir_push_log.py" "$log"
  install -m 0644 "$here/push/usir_push_urgency.py" "$urgency"
  local app=${PUSH_APP_ID:-$DEFAULT_PUSH_APP_ID} endpoints=${PUSH_ENDPOINTS:-$DEFAULT_PUSH_ENDPOINTS}
  local platform
  {
    cat "$here/push/sygnal.yaml"
    cat <<EOF

# ---- This server (install.sh) ----
apps:
  "$app.unifiedpush":
    type: usir_push_urgency.HighUrgencyWebpushPushkin
    vapid_private_key: /run/usir/vapid_private_key.pem
    vapid_contact_email: "${PUSH_CONTACT:-postmaster@$DOMAIN}"
    # Never empty: that would mean any host.
    allowed_endpoints: ["${endpoints//,/\", \"}"]
    # Three days, as long as a private message waits for its reader by default.
    ttl: 259200
  "$app.android":
    # Google's push service takes web push too (ADR 0027): the same VAPID key, no Firebase.
    type: usir_push_urgency.HighUrgencyWebpushPushkin
    vapid_private_key: /run/usir/vapid_private_key.pem
    vapid_contact_email: "${PUSH_CONTACT:-postmaster@$DOMAIN}"
    # Only Google's endpoint.
    allowed_endpoints: ["fcm.googleapis.com"]
    ttl: 259200
EOF
    if [ "$HAS_APNS" = 1 ]; then
      # A build started from Xcode gets tokens of Apple's sandbox.
      for platform in production sandbox; do
        cat <<EOF
  "$app.ios$([ "$platform" = production ] || echo .sandbox)":
    type: apns
    platform: $platform
    keyfile: /run/usir/apns_key.p8
    key_id: "$PUSH_APNS_KEY_ID"
    team_id: "$PUSH_APNS_TEAM_ID"
    topic: "$app"
    push_type: alert
    send_badge_counts: false
EOF
      done
    fi
  } >"$file.new"
  chmod 0644 "$file.new"
  mv "$file.new" "$file"
}

# admin_key_line: the directory's configuration names the key that signs the assertions
# of this server's backend by its public half, no secret: this line in [admin.keys].
admin_key_line() {
  # -W: runpy warns that the package has already loaded the module it is to run.
  docker run --rm --network none --read-only --cap-drop ALL \
    --security-opt no-new-privileges:true --user "$SYNAPSE_UID:$SYNAPSE_UID" \
    -v "$HOME_DIR/secrets/synapse/directory_assertion_key:/run/usir/directory_assertion_key:ro" \
    --entrypoint python "$IMAGE" -I -W ignore::RuntimeWarning:runpy \
    -m usir_synapse.governance.assertions /run/usir/directory_assertion_key ||
    warn "断言的密钥读不出来：$HOME_DIR/secrets/synapse/directory_assertion_key"
}

# directory_admin_section KEY_LINE: what the configuration of the directory says about
# this server, so that the directory takes the assertions of its backend.
directory_admin_section() {
  local host=${DIRECTORY_URL#https://}
  host=${host%%[:/]*}
  printf '%s\n' "[admin]" "issuer = \"$DOMAIN\"" "audience = \"${host,,}\"" \
    "origins = [\"https://$DOMAIN\"]" "[admin.keys]" "$1"
}

# The community directory's site for the ingress proxy, its configuration and what its
# database needs. Without a directory here the site is empty, as for the push gateway.
write_directory_config() {
  local config=$HOME_DIR/config key
  local site=$config/directory.caddy file=$config/directory.toml
  if [ -z "$DIRECTORY_DOMAIN" ]; then
    echo "# No community directory on this server (install.sh --directory-domain)." >"$site.new"
    mv "$site.new" "$site"
    rm -f "$file" "$config/directory-pg_hba.conf" "$config/directory-init.sql"
    return
  fi
  key=$(admin_key_line)
  [ -n "$key" ] || die "没有装上目录：它的配置里要有断言的密钥的公钥，原因见上面"
  install -m 0644 "$here/ingress/directory.caddy" "$site"
  install -m 0644 "$here/directory/pg_hba.conf" "$config/directory-pg_hba.conf"
  install -m 0644 "$here/directory/init.sql" "$config/directory-init.sql"
  {
    cat "$here/directory/directory.toml"
    cat <<EOF

# ---- This server (install.sh) ----
# What the directory asks of the server on this machine does not have to go out to the
# internet and back. host.docker.internal is this machine (compose.yaml).
[fetch.own_server]
name = "$DOMAIN"
via = "host.docker.internal"

# The backend of this server manages the directory.
$(directory_admin_section "$key")
EOF
  } >"$file.new"
  chmod 0644 "$file.new"
  mv "$file.new" "$file"
}

# The website for the ingress proxy: how it is served, and its site where it has a name of
# its own. Without a website there is nothing in the file, as for the push gateway.
write_site_config() {
  local file=$HOME_DIR/config/site.caddy
  if [ -z "$SITE_DOMAIN" ]; then
    echo "# No website on this server (install.sh --site-domain)." >"$file.new"
  else
    cat "$here/ingress/website.caddy" >"$file.new"
    if [ "$SITE_DOMAIN" != "$DOMAIN" ]; then
      echo
      cat "$here/ingress/site.caddy"
    fi >>"$file.new"
  fi
  mv "$file.new" "$file"
}

write_turn_config() {
  local file=$HOME_DIR/secrets/turnserver.conf
  {
    cat "$here/coturn/turnserver.conf"
    echo
    echo "# ---- This server (install.sh) ----"
    echo "realm=$DOMAIN"
    # Without it a client that came in on 127.0.0.1 (port443/haproxy.cfg) would be given
    # an address there to relay from.
    echo "relay-ip=$RELAY_IP"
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
  local file=$HOME_DIR/.env profiles=${PUSH_DOMAIN:+,push}${DIRECTORY_DOMAIN:+,directory}
  local directory_admin=$DIRECTORY_ADMIN site_here=no
  if [ "$SITE_DOMAIN" = "$DOMAIN" ]; then site_here=yes; elif [ -n "$SITE_DOMAIN" ]; then site_here=elsewhere; fi
  # With a directory on this server that follows from its name, and goes with it.
  if [ -n "$DIRECTORY_DOMAIN" ]; then directory_admin=no; fi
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
    printf "USIR_OPERATOR_EMAIL='%s'\n" "$OPERATOR_EMAIL"
    printf "USIR_BACKUP_DAILY='%s'\n" "$BACKUP_DAILY"
    printf "USIR_BACKUP_KEEP='%s'\n" "$BACKUP_KEEP"
    printf "USIR_BACKUP_COPY_URL='%s'\n" "$BACKUP_COPY_URL"
    printf "USIR_BACKUP_COPY_KEY_ID='%s'\n" "$BACKUP_COPY_KEY_ID"
    printf "USIR_BACKUP_COPY_KEEP='%s'\n" "$BACKUP_COPY_KEEP"
    printf "USIR_BACKUP_COPY_REGION='%s'\n" "$BACKUP_COPY_REGION"
    printf "USIR_UPDATE_CHECK='%s'\n" "$UPDATE_CHECK"
    printf "USIR_DELAYED_EVENTS='%s'\n" "$DELAYED_EVENTS"
    printf "USIR_ADMIN_FROM='%s'\n" "$ADMIN_FROM"
    printf "USIR_GOOGLE_CLIENT_IDS='%s'\n" "$GOOGLE_CLIENT_IDS"
    printf "USIR_APPLE_CLIENT_IDS='%s'\n" "$APPLE_CLIENT_IDS"
    printf "USIR_SMS_URL='%s'\n" "$SMS_URL"
    printf "USIR_SMS_SIGNATURE='%s'\n" "$SMS_SIGNATURE"
    printf "USIR_DIRECTORY_URL='%s'\n" "$DIRECTORY_SETTING"
    printf "USIR_DIRECTORY_ADMIN='%s'\n" "$directory_admin"
    printf "USIR_DIRECTORY_DOMAIN='%s'\n" "$DIRECTORY_DOMAIN"
    printf "USIR_DIRECTORY_IMAGE='%s'\n" "$DIRECTORY_IMAGE"
    printf "USIR_SITE_DOMAIN='%s'\n" "$SITE_DOMAIN"
    # Whether that is the server's own name (yes, elsewhere, or no website at all): what
    # the Caddyfile then does.
    printf "USIR_SITE_HERE='%s'\n" "$site_here"
    printf "USIR_SITE_GOOGLE_CLIENT_ID='%s'\n" "$SITE_GOOGLE_CLIENT_ID"
    printf "USIR_SITE_APPLE_CLIENT_ID='%s'\n" "$SITE_APPLE_CLIENT_ID"
    printf "USIR_SITE_IMAGE='%s'\n" "$SITE_IMAGE"
    printf "USIR_PUSH_DOMAIN='%s'\n" "$PUSH_DOMAIN"
    printf "USIR_PUSH_APP_ID='%s'\n" "$PUSH_APP_ID"
    printf "USIR_PUSH_ENDPOINTS='%s'\n" "$PUSH_ENDPOINTS"
    printf "USIR_PUSH_CONTACT='%s'\n" "$PUSH_CONTACT"
    printf "USIR_PUSH_APNS_KEY_ID='%s'\n" "$PUSH_APNS_KEY_ID"
    printf "USIR_PUSH_APNS_TEAM_ID='%s'\n" "$PUSH_APNS_TEAM_ID"
    printf "USIR_PUSH_VAPID_KEY='%s'\n" "$PUSH_VAPID_KEY"
    # The services of compose.yaml that not every server has.
    printf "COMPOSE_PROFILES='%s'\n" "${profiles#,}"
    echo "USIR_EVIDENCE_KEY='1'"
    echo "USIR_BACKUP_KEY='1'"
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
# command line (usir-admin --help), run inside its Synapse container — except
# \`upgrade\`, which runs on the host to reinstall from a newer signed release with
# bin/upgrade (ADR 0022, item 4).
if [ "\$1" = upgrade ]; then
  shift
  exec '$HOME_DIR/bin/upgrade' --home '$HOME_DIR' "\$@"
fi
exec docker compose --project-directory '$HOME_DIR' -f '$HOME_DIR/compose.yaml' \\
  exec -T -u $SYNAPSE_UID:$SYNAPSE_UID synapse \\
  usir-admin -c /config/baseline.yaml -c /config/production.yaml -c /config/server.yaml "\$@"
EOF
  chmod 0755 "$file.new"
  mv "$file.new" "$file"
  ln -sfn "$file" /usr/local/bin/usir-admin
}

# Where systemd has the units of this machine, and where an operator may have set up a daily
# backup without --backup-daily (README.md, "备份").
UNITS=/etc/systemd/system
BACKUP_CRON=/etc/cron.d/usir-backup

# The daily backup is started by systemd: small systems have no cron. When the machine was
# off at that time, it is made once the machine is back, and one that fails is tried twice
# more, half an hour apart. What bin/backup says goes to the log that copies are compared
# with (README.md), and why it failed goes to the journal.
schedule_backup() {
  local unit=$UNITS/usir-backup
  if [ -z "$BACKUP_DAILY" ]; then
    [ -e "$unit.timer" ] || return 0
    systemctl disable --now usir-backup.timer >/dev/null 2>&1 || true
    rm -f "$unit.timer" "$unit.service"
    systemctl daemon-reload
    return
  fi
  cat >"$unit.service" <<EOF
# Written by U社 install.sh (--backup-daily), and written again by its next run.
[Unit]
Description=Backup of the U社 server in $HOME_DIR
After=docker.service
StartLimitIntervalSec=6h
StartLimitBurst=3

[Service]
Type=oneshot
ExecStart=$HOME_DIR/bin/backup --keep $BACKUP_KEEP
# Made, but not stored in the cloud storage too. The next one takes it along.
SuccessExitStatus=3
StandardOutput=append:/var/log/usir-backup.log
StandardError=journal
Restart=on-failure
RestartSec=30min
EOF
  cat >"$unit.timer" <<EOF
# Written by U社 install.sh (--backup-daily), and written again by its next run.
[Unit]
Description=Daily backup of the U社 server in $HOME_DIR

[Timer]
OnCalendar=*-*-* $BACKUP_DAILY:00
Persistent=true

[Install]
WantedBy=timers.target
EOF
  # Not only start: a timer that is running would keep the time that it had.
  { systemctl daemon-reload && systemctl enable usir-backup.timer && systemctl restart usir-backup.timer; } \
    >/dev/null 2>&1 || warn "每天的自动备份没有开起来。看为什么：sudo systemctl status usir-backup.timer"
  [ ! -e "$BACKUP_CRON" ] || warn "$BACKUP_CRON 里也写着备份，这样一天会做两次。不要它了，就删掉这个文件"
}

# A few minutes apart, systemd starts again any container that Docker stopped on an error, most
# often because the disk filled and Docker could not bring it back. Only those: a container an
# operator stopped, or one that install.sh --restore is working on, exited cleanly and is left
# alone (see bin/restart-crashed). Every server gets this; there is nothing to turn off.
schedule_restart() {
  local unit=$UNITS/usir-restart
  cat >"$unit.service" <<EOF
# Written by U社 install.sh, and written again by its next run.
[Unit]
Description=Start again the U社 containers in $HOME_DIR that stopped on an error
After=docker.service
Wants=docker.service

[Service]
Type=oneshot
ExecStart=$HOME_DIR/bin/restart-crashed
StandardOutput=append:/var/log/usir-restart.log
StandardError=journal
EOF
  cat >"$unit.timer" <<EOF
# Written by U社 install.sh, and written again by its next run.
[Unit]
Description=Watch for U社 containers in $HOME_DIR that stopped on an error

[Timer]
OnBootSec=3min
OnUnitActiveSec=3min

[Install]
WantedBy=timers.target
EOF
  { systemctl daemon-reload && systemctl enable usir-restart.timer && systemctl restart usir-restart.timer; } \
    >/dev/null 2>&1 || warn "出错停着的容器自动重启没有开起来。看为什么：sudo systemctl status usir-restart.timer"
}

# ---- Lines that lose packets --------------------------------------------------------

SYSCTL=/etc/sysctl.d
CONGESTION=/proc/sys/net/ipv4/tcp_congestion_control

# send_at_full_speed: between two countries packets get lost, most of all in the evening. The
# kernel's usual way of sending takes each one for a sign that the line is full, and a picture
# needs a minute. BBR goes by how fast things arrive. All that this machine sends goes that
# way then, so an operator who has chosen another one keeps it. No server fails because of this.
send_at_full_speed() {
  local name='net[./]ipv4[./]tcp_congestion_control' own=$SYSCTL/60-usir.conf
  [ "$(cat "$CONGESTION" 2>/dev/null)" = cubic ] || return 0
  if { grep -hsE "^[[:space:]]*$name[[:space:]]*=" "${SYSCTL%.d}.conf" "$SYSCTL"/*.conf || true; } | grep -qv bbr; then
    return 0
  fi
  # A kernel without BBR, or a machine that may not choose, goes on as it was.
  { echo bbr >"$CONGESTION"; } 2>/dev/null || return 0
  mkdir -p "$SYSCTL"
  cat >"$own" <<EOF
# Written by U社 install.sh, so that pictures and files get through lines that lose packets.
# For the kernel's usual way of sending write cubic instead of bbr, and restart the machine.
net.ipv4.tcp_congestion_control = bbr
EOF
  say "这台机器发数据改用 BBR，线路丢包时也快（$own）"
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
    if [ -n "$("${git[@]}" status --porcelain -- server/deploy server/synapse-modules/usir_synapse \
      server/directory core/usir-types web/admin web/shared web/site)" ]; then
      revision+=-modified
    fi
    echo "$revision"
    return
  fi
  echo unknown
}

# What most often keeps an image from being pulled or built.
NO_DOWNLOAD="说的是下载不了（比如 timeout、Too Many Requests）的话，看 README.md 的“装不上时怎么办”，再运行一次"

# BUILD_PROXY: behind a proxy that re-terminates TLS, USIR_BUILD_CA names the proxy's CA
# bundle. A build that downloads packages then runs on the host's network with this
# shell's proxy settings, and npm and cargo trust the bundle (the build secret build_ca,
# which stays out of the image).
BUILD_PROXY=()

set_build_proxy() {
  local name
  [ -n "${USIR_BUILD_CA:-}" ] || return 0
  [ -f "$USIR_BUILD_CA" ] || die "USIR_BUILD_CA 指的文件不存在：$USIR_BUILD_CA"
  BUILD_PROXY=(--network host --secret "id=build_ca,src=$USIR_BUILD_CA")
  for name in HTTPS_PROXY https_proxy NO_PROXY no_proxy; do
    if [ -n "${!name:-}" ]; then
      BUILD_PROXY+=(--build-arg "$name=${!name}")
    fi
  done
}

# The pages of the backend: web/admin/Dockerfile builds them with Node from the
# npm lockfile into /dist of a small image, whose files are copied to $1. The
# image is removed again; Docker's build cache keeps the next build short.
build_admin_ui() {
  local dest=$1 image=usir-admin-ui:build-$$ container
  say "构建后台的网页"
  docker build --quiet "${BUILD_PROXY[@]}" -f "$root/web/admin/Dockerfile" -t "$image" \
    "$root/web" >/dev/null || die "后台网页的构建失败，原因见上面。$NO_DOWNLOAD"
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
    die "Synapse 镜像构建失败，原因见上面。$NO_DOWNLOAD"
  fi
  rm -rf "$context"
}

# fingerprint PATH...: twelve digits that change with any file of the source under these.
# An image is named after the fingerprint of what its Dockerfile.dockerignore lets through,
# so the one of the same source is used again: most versions of the server change neither
# the directory nor the website.
fingerprint() {
  (cd "$root" && find "$@" -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum |
    sha256sum | cut -c 1-12)
}

directory_revision() {
  local own=server/directory shared=core/usir-types/src
  fingerprint "$own"/{Dockerfile,Dockerfile.dockerignore,rust-toolchain.toml} \
    "$own"/{Cargo.toml,Cargo.lock,migrations,src} "$shared"/{error_codes,constants}.rs
}

# What compiling the directory takes, with the server running beside it.
DIRECTORY_BUILD_MB=3800

# The community directory, compiled here, which takes minutes.
DIRECTORY_IMAGE=""

build_directory_image() {
  [ -n "$DIRECTORY_DOMAIN" ] || return 0
  DIRECTORY_IMAGE=usir-directory:$(directory_revision)
  if docker image inspect "$DIRECTORY_IMAGE" >/dev/null 2>&1; then return 0; fi
  say "编译社群目录，镜像是 $DIRECTORY_IMAGE。第一次要几分钟"
  local memory
  memory=$(awk '/^MemTotal:/ {print int($2 / 1024)}' /proc/meminfo)
  if [ "${memory:-0}" -lt "$DIRECTORY_BUILD_MB" ]; then
    warn "这台机器只有 ${memory:-0} MB 内存，编译目录要 4 GB 左右。内存不够时系统会停掉占得最多的程序，可能是正在跑的 Synapse 或者数据库"
  fi
  docker build --quiet "${BUILD_PROXY[@]}" -f "$root/server/directory/Dockerfile" \
    -t "$DIRECTORY_IMAGE" "$root" >/dev/null || die "社群目录的镜像构建失败，原因见上面。$NO_DOWNLOAD"
}

site_revision() {
  local own=web/site
  fingerprint "$own"/{Dockerfile,Dockerfile.dockerignore,.nvmrc,package.json} \
    "$own"/{package-lock.json,content,src,tools} web/shared/{constants.ts,error_codes.ts,icon.svg}
}

# What builds the website's pages, for bin/publish-site. No container of compose.yaml is
# made from it, and no server waits for its website: when it cannot be built, that is said,
# and the one of the version before goes on building the pages, if there is one.
SITE_IMAGE=""

build_site_image() {
  [ -n "$SITE_DOMAIN" ] || return 0
  SITE_IMAGE=usir-site:$(site_revision)
  if docker image inspect "$SITE_IMAGE" >/dev/null 2>&1; then return 0; fi
  say "准备构建官网用的镜像 $SITE_IMAGE"
  if docker build --quiet "${BUILD_PROXY[@]}" -f "$root/web/site/Dockerfile" \
    -t "$SITE_IMAGE" "$root/web" >/dev/null; then return 0; fi
  SITE_IMAGE=$(stored USIR_SITE_IMAGE)
  if ! docker image inspect "$SITE_IMAGE" >/dev/null 2>&1; then SITE_IMAGE=""; fi
  warn "官网的镜像构建失败，原因见上面，服务器照常装${SITE_IMAGE:+，官网先用以前那一版的}。$NO_DOWNLOAD"
}

# The website's pages, by this version and these settings. When they cannot be built, for
# a text that bin/publish-site was given before, say, that keeps no server from an upgrade
# or a restore: the pages stay as they are, and the self-check says where there are none.
publish_site() {
  if [ -z "$SITE_DOMAIN" ]; then
    # What bin/publish-site was given stays, for when the option comes back.
    find "${HOME_DIR:?}/data/site/www" -mindepth 1 -delete
    return 0
  fi
  # build_site_image has said why there is nothing to build them with.
  [ -n "$SITE_IMAGE" ] || return 0
  "$HOME_DIR/bin/publish-site" ||
    warn "官网的页面没有换成新的，原因见上面，服务器照常装。改好以后运行 $HOME_DIR/bin/publish-site"
}

compose() {
  docker compose --project-directory "$HOME_DIR" -f "$HOME_DIR/compose.yaml" "$@"
}

# The images of this server's containers, one a line, as compose.yaml names them.
container_images() {
  local -a ids
  mapfile -t ids < <(docker ps -aq --filter label=com.docker.compose.project=usir)
  [ "${#ids[@]}" = 0 ] || docker inspect --format '{{.Config.Image}}' "${ids[@]}" | sort -u
}

OLD_IMAGES=""

# The images that are not built here, before anything stops: when one cannot be had, the
# server installed so far keeps running.
pull_images() {
  local image
  say "下载镜像"
  while read -r image; do
    if [ "$image" = "$IMAGE" ] || docker image inspect "$image" >/dev/null 2>&1; then continue; fi
    docker pull --quiet "$image" >/dev/null || die "镜像 $image 没有下载下来，原因见上面。$NO_DOWNLOAD"
  done <<<"$(compose config --images)"
}

start() {
  OLD_IMAGES=$(container_images)
  say "启动服务器（数据库、Synapse、入口代理、中继和它的统计，443 端口的分流${PUSH_DOMAIN:+，推送网关}${DIRECTORY_DOMAIN:+，社群目录和它的数据库}）"
  # `up` leaves a service alone whose profile is off, and its network.
  if [ -z "$PUSH_DOMAIN" ]; then
    compose --profile push rm --stop --force push >/dev/null 2>&1 || true
    docker network rm usir_push >/dev/null 2>&1 || true
  fi
  if [ -z "$DIRECTORY_DOMAIN" ]; then
    # data/directory-db stays, for when the option comes back.
    compose --profile directory rm --stop --force directory directory-db >/dev/null 2>&1 || true
    docker network rm usir_directory >/dev/null 2>&1 || true
    docker volume rm usir_directory-socket >/dev/null 2>&1 || true
  fi
  if ! compose up -d --force-recreate --remove-orphans --wait --wait-timeout 300; then
    compose ps || true
    rollback_hint
    die "有容器没有正常启动。看日志：cd $HOME_DIR && docker compose logs synapse（或者 db、ingress、port443、turn、turn-stats${PUSH_DOMAIN:+、push}${DIRECTORY_DOMAIN:+、directory、directory-db}）"
  fi
}

# After an upgrade the images that only the version before used: a gigabyte each time
# that all of them change. Docker keeps one that another container still uses. And what
# older versions left in the build cache, which Docker itself clears only when the disk
# is nearly full.
remove_old_images() {
  local image now
  now=$(container_images)
  {
    docker image ls --format '{{.Repository}}:{{.Tag}}' usir-synapse
    docker image ls --format '{{.Repository}}:{{.Tag}}' usir-directory
    docker image ls --format '{{.Repository}}:{{.Tag}}' usir-site
    echo "$OLD_IMAGES"
  } | while read -r image; do
    if [ -n "$image" ] && ! grep -Fqx -- "$image" <<<"$now"$'\n'"$SITE_IMAGE"; then
      docker image rm "$image" >/dev/null 2>&1 || true
    fi
  done
  docker builder prune --force --filter until=168h >/dev/null 2>&1 || true
}

selfcheck() {
  say "自检"
  "$HOME_DIR/bin/selfcheck"
}

MAIL_TRIED=""

# One email to the operator, when an option about mail was given now. Nothing else shows a
# typo in the address: whatever the server has to say goes to somebody else from then on. The
# summary tells what came of it. A server from a backup may be one to practise with, while the
# one it comes from still runs.
try_operator_email() {
  local option given=$SMTP_PASSWORD_FILE
  [ -n "$OPERATOR_EMAIL" ] && [ -z "$RESTORE_FILE" ] || return 0
  for option in --operator-email --smtp-host --smtp-port --smtp-security --smtp-user --mail-from; do
    given+=${ARG[$option]+yes}
  done
  [ -n "$given" ] || return 0
  say "给 $OPERATOR_EMAIL 寄一封信试试"
  # It gives up by itself after 15 seconds without an answer, but not on one that never ends.
  # `timeout` runs it in the background of the terminal: reading from that would stop it for
  # good, and `docker compose exec` reads whatever it is given.
  MAIL_TRIED=$(timeout 60 "$HOME_DIR/bin/usir-admin" test-email </dev/null 2>&1) ||
    MAIL_TRIED=${MAIL_TRIED:-"给 $OPERATOR_EMAIL 的信没有寄成：邮件服务器一分钟里没有答完。再试一次：usir-admin test-email"}
}

FIRST_INVITES="" FIRST_LINK=""

# On the first install only: the invite codes, and a login link for the backend.
issue_first_access() {
  local marker=$HOME_DIR/.first-invites-issued
  [ ! -e "$marker" ] || return 0
  if [ "$INVITES" -gt 0 ]; then
    FIRST_INVITES=$("$HOME_DIR/bin/usir-admin" invite create --count "$INVITES" --max-uses 1 \
      --days "$INVITE_DAYS" --name install) || die "邀请码没有发出来：usir-admin invite create --help"
  fi
  touch "$marker"
  # Made last, as it is not good for long. What it says about itself on standard
  # error is left out: nobody could tell there which link is meant.
  FIRST_LINK=$("$HOME_DIR/bin/usir-admin" link --name install --minutes "$LINK_MINUTES" 2>/dev/null) ||
    warn "后台的登录链接没有签发出来，看原因：usir-admin link --name install"
}

site_summary() {
  local app_has missing=""
  echo "  官网：https://$SITE_DOMAIN/。放上 App 的新版本、改上面的文字：$HOME_DIR/bin/publish-site --help"
  if [ -n "$GOOGLE_CLIENT_IDS" ] && [ -z "$SITE_GOOGLE_CLIENT_ID" ]; then missing+="、Google"; fi
  if [ -n "$APPLE_CLIENT_IDS" ] && [ -z "$SITE_APPLE_CLIENT_ID" ]; then missing+="、Apple"; fi
  if [ -n "$missing" ]; then
    echo "    用 ${missing#、} 注册的人现在不能在官网上注销账号，只能在 App 里：--site-google-client-id、--site-apple-client-id"
  fi
  # The app's links lead to the name that is built into it.
  app_has=$(built_in WEBSITE_DOMAIN)
  if [ "$SITE_DOMAIN" != "$app_has" ]; then
    echo "    App 里写的官网是 $app_has，和这里的不同：App 给出的链接到不了这个官网"
  fi
}

# What the app's configuration says about the push gateway. No secret.
push_summary() {
  local app=${PUSH_APP_ID:-$DEFAULT_PUSH_APP_ID} url=https://$PUSH_DOMAIN/_matrix/push/v1/notify key
  key=$(vapid_public_key)
  echo "  推送网关：给 $app 推送。App 的配置里要有："
  echo "    地址          $url"
  echo "    VAPID 公钥    $key"
  echo "    UnifiedPush   $app.unifiedpush"
  echo "    安卓（谷歌）  $app.android"
  if [ "$HAS_APNS" = 1 ]; then
    echo "    iOS           $app.ios，从 Xcode 直接装的是 $app.ios.sandbox"
  else
    echo "    iOS           没有设置苹果推送的密钥（--push-apns-key-file）"
  fi
  if [ "$(built_in PUSH_GATEWAY_URL)" != "$url" ]; then
    echo "    App 里写的地址是 $(built_in PUSH_GATEWAY_URL)，和这里的不同：App 的推送不经过这个网关"
  elif [ "$(built_in PUSH_VAPID_PUBLIC_KEY)" != "$key" ]; then
    echo "    App 里写的 VAPID 公钥不是这一个：安卓手机收不到这个网关的推送"
  fi
}

# The other servers look for the project's directory under one name, so that is the one it
# has to have.
directory_summary() {
  local official
  official=$(official_directory)
  if [ -n "$DIRECTORY_DOMAIN" ]; then
    echo "  社群目录：$DIRECTORY_URL，装在这台服务器上，由它的后台管理"
    if [ "$DIRECTORY_URL" = "$official" ]; then
      echo "    别的服务器不用设置就连它"
    else
      echo "    别的服务器用 --directory-url $DIRECTORY_URL 连它"
      [ "https://directory.$DOMAIN" != "$official" ] ||
        echo "    官方的目录要装在 directory.$DOMAIN：没有设置过的服务器连的都是那里"
    fi
  elif [ -z "$DIRECTORY_SETTING" ]; then
    echo "  社群目录：$DIRECTORY_URL，U社 官方的。不用它，就给 --directory-url \"\""
  else
    echo "  社群目录：$DIRECTORY_URL"
    if [ "$DIRECTORY_ADMIN" = yes ]; then
      echo "  这台服务器的后台管理这个目录。目录的配置里要有："
      directory_admin_section "$(admin_key_line)" | sed 's/^/    /'
    fi
  fi
}

summary() {
  echo
  echo "U社 服务器装好了：https://$DOMAIN"
  if [ "$TLS" = internal ]; then
    echo "  证书：Caddy 自签的测试证书。其他服务器和 App 不认它，只能用来测试"
  else
    echo "  证书：Let's Encrypt，自动续期"
  fi
  echo "  中继：$PUBLIC_IP 的 3478 端口（UDP 和 TCP）和 443 端口（TCP，和网页共用），转发用 UDP 49152-49999"
  echo "  中继的流量：每个账号每天 2 GiB，超过后当天不能再用。改：usir-admin config set relay.daily_mib=<MiB>"
  if [ -n "$SMTP_HOST" ]; then
    echo "  邮箱验证码：经 $SMTP_HOST 发送"
  else
    echo "  邮箱验证码：没有设置邮件服务器，不开放邮箱注册（--smtp-host 可以加上）"
  fi
  if [ -n "$SMS_URL" ]; then
    local token=没有令牌
    if [ -s "$HOME_DIR/secrets/synapse/sms_token" ]; then token=带着令牌; fi
    echo "  手机验证码：经 $SMS_URL 发送，$token"
  fi
  if [ -n "$DIRECTORY_URL" ]; then directory_summary; fi
  if [ -n "$SITE_DOMAIN" ]; then site_summary; fi
  if [ -n "$PUSH_DOMAIN" ]; then push_summary; fi
  echo "  注册要邀请码。关掉：usir-admin config set auth.invite_code_required=false"
  if [ "$UPDATE_CHECK" = no ]; then
    echo "  新版本：不查（--update-check yes 可以打开）。请自己留意安全更新"
  else
    echo "  新版本：每天查一次，在自检和网页后台里提示"
  fi
  if [ -n "$OPERATOR_EMAIL" ]; then
    local when="缺安全更新、有新的举报"
    [ "$UPDATE_CHECK" = yes ] || when="有新的举报"
    echo "  给你的邮件：$when，磁盘、备份或者证书要你处理时，发到 $OPERATOR_EMAIL"
    [ -z "$MAIL_TRIED" ] || sed 's/^usir-admin：//; s/^/    /' <<<"$MAIL_TRIED"
  elif [ -n "$SMTP_HOST" ]; then
    echo "  给你的邮件：不发。缺安全更新、有新的举报、磁盘快满时想收到，加上 --operator-email"
  else
    echo "  给你的邮件：没有设置邮件服务器，发不了。有没有新的举报，磁盘和备份怎样，请自己到网页后台看"
  fi
  if [ -n "$FIRST_INVITES" ]; then
    echo
    echo "第一批邀请码，每个能用 1 次，$INVITE_DAYS 天内有效。只显示这一次："
    local code
    while read -r code; do
      printf '  %s\n' "$code"
    done <<<"$FIRST_INVITES"
  fi
  if [ -n "$FIRST_LINK" ]; then
    echo
    echo "后台的登录链接，在浏览器里打开。$LINK_MINUTES 分钟内有效，只能用一次，只显示这一次："
    printf '  %s\n' "$FIRST_LINK"
  fi
  echo
  echo "后台：https://$DOMAIN/admin/。登录链接用 usir-admin link --name <你的名字> 签发，一次有效"
  if [ -n "$ADMIN_FROM" ]; then
    echo "  只有这些地址打得开：$ADMIN_FROM。换掉或者去掉：sudo usir-admin upgrade --admin-from <地址>，去掉就给空的值"
  fi
  echo "管理：usir-admin invite create | list | revoke，usir-admin config get | set（usir-admin --help）"
  echo "自检：$HOME_DIR/bin/selfcheck。升级：sudo usir-admin upgrade，版本变了会先备份到 $HOME_DIR/backups/before-upgrade"
  if [ -n "$BACKUP_DAILY" ]; then
    echo "备份：每天 $BACKUP_DAILY 自动做（这台机器的时区是 $(date +%z)），写到 $HOME_DIR/backups，留最新的 $BACKUP_KEEP 个"
  else
    echo "备份：$HOME_DIR/bin/backup，服务器不用停，写到 $HOME_DIR/backups"
    [ -e "$BACKUP_CRON" ] || echo "  每天自动做一次：sudo usir-admin upgrade --backup-daily 03:30"
  fi
  # shellcheck disable=SC1111 # Chinese quotation marks in the text
  if [ -n "$BACKUP_COPY_URL" ]; then
    local bucket=${BACKUP_COPY_URL#https://}
    echo "  做好以后再存一份到 ${bucket%%/*}，那里留最新的 ${BACKUP_COPY_KEEP:-${BACKUP_KEEP:-7}} 个"
  else
    echo "  服务器坏了，这些备份也就没了：请复制到另一台机器上，或者让它每次再存一份到云存储（README.md 的“存到云存储”）"
  fi
  if [ "$NEW_BACKUP_KEY" = 1 ]; then
    echo "  新生成了备份的密钥 $HOME_DIR/secrets/backup_key。现在就另外存一份，比如存进密码管理器：它不在备份里，没有它备份就解不开"
  else
    echo "  备份只有备份的密钥（$HOME_DIR/secrets/backup_key）解得开，它不在备份里：另外存一份，恢复时要用"
  fi
  if [ -n "$RESTORED" ]; then
    echo "  这台服务器是从备份恢复的：$(basename "$RESTORE_FILE")，$(sed -n 's/^created=//p' <<<"$RESTORED" | head -n 1) 做的。备份之后的变化都没有了："
    # shellcheck disable=SC1111 # Chinese quotation marks in the text
    if [ "$LOGOUT_ALL" = 1 ]; then
      echo "  所有设备都要重新登录。那以后更换的密钥身份回到了旧的，见 README.md 的“从备份恢复”"
    else
      echo "  那以后登出、移除的设备又能登录，更换的密钥身份回到了旧的，见 README.md 的“从备份恢复”。让所有设备重新登录：$HOME_DIR/bin/logout-all"
    fi
  fi
  if [ "$NEW_SECRETS" = 1 ]; then new_secrets_summary; fi
  echo "防火墙要放行：TCP 80、443，UDP 和 TCP 3478，UDP 49152-49999"
}

# What --new-secrets has done, and what it leaves to the operator.
new_secrets_summary() {
  local s=$HOME_DIR/secrets provider=""
  echo "换掉了：后台链接的密钥、中继的密钥和密码、签名密钥、证书、备份的密钥。接着按 README.md 的“数据库或备份落到别人手里”做完剩下的："
  if [ -n "$OLD_BACKUP_KEY" ]; then
    echo "  以前的备份只有旧的密钥解得开：$OLD_BACKUP_KEY"
  fi
  if [ -s "$s/synapse/smtp_password" ]; then provider+="、SMTP 密码（--smtp-password-file）"; fi
  if [ -s "$s/synapse/sms_token" ]; then provider+="、短信网关的令牌（--sms-token-file）"; fi
  if [ -s "$s/push/apns_key.p8" ]; then provider+="、苹果推送的密钥（--push-apns-key-file）"; fi
  if [ -s "$s/backup_copy_secret" ]; then provider+="、云存储的密钥（--backup-copy-secret-file）"; fi
  if [ -n "$provider" ]; then
    echo "  这些是别家给的，要在那里作废，再把新的交给 sudo usir-admin upgrade：${provider#、}"
  fi
  if [ -n "$DIRECTORY_DOMAIN" ]; then
    echo "  给目录签断言的密钥也换了，这台服务器上的目录已经只认新的"
  elif [ "$DIRECTORY_ADMIN" = yes ]; then
    echo "  给目录签断言的密钥也换了：把上面的 [admin] 一节放进目录的配置，后台才能接着管理目录"
  fi
  if [ "$LOGOUT_ALL" = 0 ]; then
    echo "  设备的令牌没有换。还没有让所有设备重新登录的话：$HOME_DIR/bin/logout-all"
  fi
  echo "  以前的备份里都是旧的密钥。现在就做一个新的：$HOME_DIR/bin/backup"
}

# Keeps the signed release manifest this install was checked against, where the website
# reads the version and install.sh's SHA-256 (ADR 0022; WP10 bin/publish-site). An unsigned
# install (--ref, or main before there are keys) keeps none and clears a stale one.
persist_release() {
  if [ -n "${USIR_SIGNED_MANIFEST:-}" ] && [ -f "$USIR_SIGNED_MANIFEST" ]; then
    install -m 0644 "$USIR_SIGNED_MANIFEST" "$HOME_DIR/signed-release.json"
  else
    rm -f "$HOME_DIR/signed-release.json"
  fi
}

main() {
  parse_args "$@"
  if [ "$CHECK_ONLY" = 1 ]; then
    [ -x "$HOME_DIR/bin/selfcheck" ] || die "$HOME_DIR 里没有装好的服务器"
    # Not exec: the trap must still remove a downloaded source.
    "$HOME_DIR/bin/selfcheck"
    return
  fi
  if [ -n "$RESTORE_FILE" ]; then
    [ "$(id -u)" = 0 ] || die "要用 root 运行：在命令前面加上 sudo" 2
    check_restore_target
  else
    refuse_half_done_restore
    load_settings
  fi
  check_machine
  ensure_docker
  ensure_age
  check_other_install
  if [ -n "$RESTORE_FILE" ]; then
    clear_unfinished_restore
    unpack_backup
    load_settings
  fi
  find_addresses
  check_ports
  prepare_home
  ensure_backup_key
  backup_before_upgrade
  ensure_secrets
  copy_files
  set_build_proxy
  build_image
  build_directory_image
  build_site_image
  write_server_yaml
  write_turn_config
  write_stats_config
  write_push_config
  write_directory_config
  write_site_config
  write_env
  write_admin_command
  persist_release
  if [ -n "$RESTORE_FILE" ]; then
    restore_database
  fi
  publish_site
  renew_identity
  pull_images
  send_at_full_speed
  start
  schedule_backup
  schedule_restart
  remove_old_images
  local status=0
  selfcheck || status=$?
  if [ "$status" != 0 ]; then
    rollback_hint
    # shellcheck disable=SC1111 # Chinese quotation marks in the text
    die "自检没有全部通过，见上面的“没通过”。改好后用同样的命令再运行一次，或者只运行 $HOME_DIR/bin/selfcheck"
  fi
  try_operator_email
  issue_first_access
  summary
}

main "$@"
