#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Backups of the U社 server installed in the directory above this script.
# install.sh copies it to <USIR_HOME>/bin/backup and runs it before an upgrade;
# run it as root at any time, also from cron, while the server runs:
#
#   /opt/usir/bin/backup [--to DIR] [--keep N]
#   /opt/usir/bin/backup --verify FILE [--key KEYFILE]
#   /opt/usir/bin/backup --copy-check
#
# A backup is one file, usir-backup-<server name>-<UTC time>.tar.age: a tar
# archive encrypted with age to the server's backup key. install.sh makes the
# key once, secrets/backup_key, and its public half, secrets/backup_recipient,
# which is all that making a backup needs. The key is not in the backup and
# nothing in the backup can be read without it, so the operator keeps a copy of
# it away from the server (threat model wp1-login, attacker E). The archive
# holds, in this order:
#
#   MANIFEST        format, server name, version and time; no secret
#   db.dump         pg_dump of the database, taken first: one consistent snapshot
#   directory.dump  the same of the community directory's database, only where the
#                   server has the directory (install.sh --directory-domain)
#   .env            the options of install.sh
#   secrets/        every secret but the backup key
#   data/synapse/   Synapse's media and signing key
#   data/caddy/     the certificates and the ACME account
#   data/site/given/  what the website is built from besides this version (publish-site),
#                   only where the server has the website (install.sh --site-domain)
#
# PostgreSQL's own files are not in it (the dumps replace them), nor config/ and the
# website's pages, which install.sh writes again. A backup holds directories and regular files
# only, which is what --unpack takes: a symbolic link (data on another disk
# linked into place), a FIFO or a device file in the install stops the backup
# before the dump, and what went into the archive is checked by the same rule
# before the backup counts as made. While the archive is made, the dumps lie
# unencrypted in <home>/backups/.stage.* on this machine, readable by root
# only, also when --to names another disk: no plain copy reaches the place
# where backups are kept. A run that is cut off leaves it there and the next
# run removes it; one run at a time (a lock in <home>/backups). Backups go, and
# --unpack unpacks, only into a directory that nobody but root can write to
# (safe_dir). No backup is made while a restore into the install is unfinished.
#
# With install.sh --backup-copy-url each new backup in <home>/backups is stored
# once more, in cloud storage (copy_away); --copy-check tries that out.
#
# install.sh --restore FILE --backup-key KEYFILE puts a server back from a
# backup, on a new machine or into an empty --home. It unpacks the file with
# `backup --unpack FILE --key KEYFILE --into DIR`, which checks what is inside
# before and after unpacking. README.md next to this file has the steps.

set -euo pipefail
umask 077
# Whatever language the machine is set to (install.sh says why).
export LC_ALL=C.UTF-8

# The format of a backup. After a failed upgrade install.sh offers the way back
# with the version before (--ref), which restores the backup made before the
# upgrade, and offers it only when that version's bin/backup has this same
# FORMAT line. So a backup that an earlier backup.sh would refuse or read
# otherwise (a new part or path, another kind of entry, another layout) needs a
# new FORMAT, and check_manifest then has to accept the formats before it too.
FORMAT=usir-server-backup-1
# With directory.dump or data/site/given, for servers that have the community directory
# or the website; all others stay with the format that versions before it read too.
FORMAT_OFFICIAL=usir-server-backup-2
# Room left on a disk after the dump or the backup, in KiB: enough for the database to go
# on until somebody has made more, also where the disk is written to by others meanwhile.
MARGIN_KB=1048576
# A backup made before an upgrade goes with the first new backup after this many days
# (prune). Where one is made every day, that is 30 days at most, which is what the official
# server promises for its backups (docs/launch.md).
BEFORE_UPGRADE_DAYS=29
# How long a backup waits for another one to finish, in seconds.
LOCK_WAIT=3600
# The exit status when a backup was made and could not be stored in the cloud storage too.
# To systemd that is no failure (install.sh, schedule_backup): it would have another made.
NOT_COPIED=3
# The owners and groups a restore keeps: root and those that install.sh gives
# files to (its POSTGRES_UID, SYNAPSE_UID, PUSH_UID and VALKEY_UID, and
# COTURN_GID as a group only).
KNOWN_OWNERS="0 70 991 992 999"
KNOWN_GROUPS="0 70 991 992 999 65534"
# install.sh's mark of a restore not finished (its RESTORE_MARK): the files of a
# backup are in place, the database is not back yet.
RESTORE_MARK=.restore-unfinished

say() { printf '==> %s\n' "$*"; }
warn() { printf '注意：%s\n' "$*" >&2; }
die() {
  printf '错误：%s\n' "$1" >&2
  exit "${2:-1}"
}

usage() {
  cat <<'EOF'
用法：sudo /opt/usir/bin/backup [--to DIR] [--keep N]
      /opt/usir/bin/backup --verify FILE [--key KEYFILE]
      /opt/usir/bin/backup --copy-check

把这台 U社 服务器备份成一个加密的文件：数据库、密钥、Synapse 的文件和证书，装了社群目录的还有
目录的数据库，装了官网的还有给过 publish-site 的东西。服务器不用停。
备份用 secrets/backup_recipient 加密，只有 secrets/backup_key 解得开。这个密钥不在备份里：
另外存一份，恢复时要用。做好以后，升级前自动做的备份（backups/before-upgrade）满 29 天的删掉。
设置过云存储的（install.sh --backup-copy-url），写在默认目录的备份再往那里存一份。备份做好了，
这一份却没有存成时，退出码是 3。

  --to DIR        备份写到哪个目录，默认 <安装目录>/backups。只有 root 写得进去的目录才行
  --keep N        写好后这个目录里只留这台服务器最新的 N 个备份，更早的删掉
  --verify FILE   不备份，检查一个备份文件：解得开，该有的都有，没有不该有的
  --key KEYFILE   --verify 和 --unpack 用的密钥，默认 <安装目录>/secrets/backup_key
  --unpack FILE   检查一个备份文件，解开到 --into 给的空目录（install.sh --restore 用它）
  --into DIR      --unpack 解开到哪个空目录。只有 root 写得进去的目录才行，解开时改成只有 root 进得去
  --copy-check    不备份，试一下往云存储存不存得进去，说出那里有几个备份、最新的是什么时候的
  --home DIR      安装目录，默认是这个脚本所在目录的上一级
  -h, --help      显示这段说明
EOF
}

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
HOME_DIR=$(dirname "$here")
DEST=""
KEEP=""
VERIFY=""
UNPACK=""
INTO=""
KEY=""
COPY_CHECK=0

parse_args() {
  while [ $# -gt 0 ]; do
    case $1 in
      --to | --keep | --verify | --key | --home | --unpack | --into)
        [ $# -ge 2 ] || die "$1 后面要跟一个值" 2
        case $1 in
          --to) DEST=$2 ;;
          --keep) KEEP=$2 ;;
          --verify) VERIFY=$2 ;;
          --key) KEY=$2 ;;
          --home) HOME_DIR=$2 ;;
          --unpack) UNPACK=$2 ;;
          --into) INTO=$2 ;;
        esac
        shift 2
        ;;
      --copy-check)
        COPY_CHECK=1
        shift
        ;;
      -h | --help)
        usage
        exit 0
        ;;
      *) die "不认识的选项 $1（--help 看用法）" 2 ;;
    esac
  done
  if [ "$COPY_CHECK" = 1 ] && [ -n "$DEST$KEEP$VERIFY$UNPACK$INTO$KEY" ]; then
    die "--copy-check 不和别的选项一起用" 2
  fi
  if [ -n "$KEEP" ] && ! [[ $KEEP =~ ^[1-9][0-9]{0,3}$ ]]; then
    die "--keep 要是 1 到 9999 之间的整数" 2
  fi
  if [ -n "$VERIFY" ] && [ -n "$UNPACK" ]; then
    die "--verify 和 --unpack 不能一起用" 2
  fi
  if [ -n "$VERIFY$UNPACK" ] && [ -n "$DEST$KEEP" ]; then
    die "--to 和 --keep 只用于做备份，不和 --verify、--unpack 一起用" 2
  fi
  if [ -z "$VERIFY$UNPACK" ] && [ -n "$KEY" ]; then
    die "--key 只和 --verify 或 --unpack 一起用：做备份只要公钥 secrets/backup_recipient" 2
  fi
  if [ -z "$UNPACK" ] && [ -n "$INTO" ]; then
    die "--into 只和 --unpack 一起用" 2
  fi
}

# The installation this script works on, as an absolute path.
installed_home() {
  [ -r "$HOME_DIR/.env" ] && [ -r "$HOME_DIR/compose.yaml" ] ||
    die "$HOME_DIR 里没有装好的 U社 服务器（--home 给出安装目录）" 2
  HOME_DIR=$(cd "$HOME_DIR" && pwd -P)
}

# A value stored by install.sh in .env, written as KEY='value'.
setting() {
  sed -n "s/^$1='\\(.*\\)'\$/\\1/p" "$HOME_DIR/.env" | tail -n 1
}

compose() {
  docker compose --project-directory "$HOME_DIR" -f "$HOME_DIR/compose.yaml" "$@"
}

# ---- What a backup holds -------------------------------------------------------

# entries_of_listing: `tar -tv` on standard input as "type name" lines. tar
# writes odd characters in names as escapes, so each entry is one line.
entries_of_listing() {
  awk '{
    type = substr($0, 1, 1)
    name = $0
    sub(/^[^ ]+ +[^ ]+ +[^ ]+ +[^ ]+ +[^ ]+ /, "", name)
    print type " " name
  }'
}

# entries_of_tree DIR: what lies under DIR, in the same form, one line each. A
# line break in a name shows as "?" (tar's listing writes it as \n), so that a
# name neither splits into two entries nor makes one up: a backup that holds
# such a name restores, as backup and --verify said it would. Directories end
# in a slash as in tar's listing; a regular file with more than one link shows
# as "f", anything else by its find type, so neither passes check_entries.
entries_of_tree() {
  (cd "$1" && find . -mindepth 1 \( -type d -printf 'd %P/\0' \) -o \
    \( -type f -links 1 -printf '- %P\0' \) -o -printf '%y %P\0') | one_per_line
}

# one_per_line: names ended by NUL on standard input, one per line, a line break
# in a name shown as "?".
one_per_line() {
  tr '\n\0' '?\n'
}

# check_entries: "type name" lines on standard input. Only directories and
# regular files, under the names a backup has (and data/ and data/site/, which
# unpacking makes), never the backup key, and the files a restore cannot do
# without; prints how many files there are. Only those files' names are kept in
# memory.
check_entries() {
  awk '
    BEGIN {
      n = split("MANIFEST db.dump .env secrets/postgres_password secrets/synapse/identity_key", needed, " ")
      for (i = 1; i <= n; i++) need[needed[i]] = 1
    }
    {
      type = substr($0, 1, 1)
      name = substr($0, 3)
      if (type != "-" && type != "d") {
        print "备份文件里有链接或特殊文件：" name > "/dev/stderr"
        bad = 1
        next
      }
      if (name ~ /^\// || name ~ /(^|\/)\.\.(\/|$)/ || name ~ /^secrets\/backup_key/ ||
          name !~ /^(MANIFEST|db\.dump|directory\.dump|\.env|\.first-invites-issued|secrets\/.*|data\/(site\/)?|data\/(synapse|caddy|site\/given)\/.*)$/) {
        print "备份文件里有不该有的内容：" name > "/dev/stderr"
        bad = 1
        next
      }
      if (type == "-") {
        if (name in need) seen[name] = 1
        files++
      }
    }
    END {
      for (i = 1; i <= n; i++) {
        if (!(needed[i] in seen)) {
          print "备份文件里缺少 " needed[i] > "/dev/stderr"
          bad = 1
        }
      }
      if (bad) exit 1
      print files + 0
    }
  '
}

manifest_value() {
  sed -n "s/^$1=//p" <<<"$2" | head -n 1
}

# check_manifest: MANIFEST on standard input; prints it back.
check_manifest() {
  local manifest domain
  manifest=$(cat)
  grep -qx -e "format=$FORMAT" -e "format=$FORMAT_OFFICIAL" <<<"$manifest" ||
    die "不认识这个备份的格式（要 $FORMAT 或者 $FORMAT_OFFICIAL）"
  domain=$(manifest_value domain "$manifest")
  [ -n "$domain" ] || die "备份的 MANIFEST 里没有服务器名"
  [[ $domain =~ ^[a-z0-9]([a-z0-9.-]*[a-z0-9])?$ ]] || die "备份的 MANIFEST 里的服务器名不是一个域名"
  printf '%s\n' "$manifest"
}

# server_of DIR: the server a backup is of, by MANIFEST and .env in DIR, which
# must name the same one: a restore takes the name from both.
server_of() {
  local manifest domain settings name
  for name in MANIFEST .env; do
    [ -f "$1/$name" ] && [ ! -L "$1/$name" ] || die "备份文件里缺少 $name"
  done
  manifest=$(check_manifest <"$1/MANIFEST")
  domain=$(manifest_value domain "$manifest")
  settings=$(sed -n "s/^USIR_DOMAIN='\\([^']*\\)'\$/\\1/p" "$1/.env" | tail -n 1)
  [ "$settings" = "$domain" ] ||
    die "备份里的设置（.env）是 ${settings:-没有服务器名}，MANIFEST 写的是 $domain：这个备份不能用"
  printf '%s\n' "$domain"
}

# has_signing_key DOMAIN ENTRIES: the backup, as "type name" lines in ENTRIES,
# holds the server's signing key, without which it would be another server.
has_signing_key() {
  grep -qxF -- "- data/synapse/$1.signing.key" "$2" ||
    die "备份里没有服务器的签名密钥 data/synapse/$1.signing.key：这个备份不能用"
}

# has_directory_dump DIR ENTRIES: a backup of a server with the community directory, as
# .env in DIR says, holds the directory's database. Without it a restore would put an
# empty directory in its place.
has_directory_dump() {
  if grep -a -q "^USIR_DIRECTORY_DOMAIN='[^']" "$1/.env" && ! grep -qxF -- "- directory.dump" "$2"; then
    die "备份里没有社群目录的数据库 directory.dump，可是设置（.env）里有目录：这个备份不能用"
  fi
}

# list KEYFILE FILE ENTRIES: the backup decrypted once, what tar lists of it
# written to ENTRIES as "type name" lines and checked by check_entries, which
# prints the number of files.
list() {
  age -d -i "$1" "$2" | tar --numeric-owner -tvf - | entries_of_listing >"$3" ||
    die "备份文件解不开：密钥不对，或者文件不完整、被改过"
  check_entries <"$3"
}

check_key() {
  [ -r "$1" ] || die "读不到密钥：$1（用 --key 给出密钥文件）" 2
  age-keygen -y "$1" >/dev/null 2>&1 || die "$1 不是 age 的密钥文件" 2
}

# ---- --verify and --unpack -----------------------------------------------------

# Needs no installation when --key names the key, so that a copy of the backups
# can be checked on another machine, one trusted with the key. Checks what
# --unpack checks, but for what only unpacking shows (a file that changed
# between two reads).
verify() {
  if [ -z "$KEY" ]; then
    local home=$HOME_DIR
    HOME_DIR=$(cd "$home" 2>/dev/null && pwd -P) || die "没有这个目录：$home" 2
    KEY=$HOME_DIR/secrets/backup_key
  fi
  [ -r "$VERIFY" ] || die "读不到备份文件：$VERIFY" 2
  check_key "$KEY"
  say "检查 $(basename "$VERIFY")"
  local files domain sha
  SCRATCH=$(mktemp -d)
  trap cleanup EXIT
  files=$(list "$KEY" "$VERIFY" "$SCRATCH/entries")
  # Read only now that the listing holds nothing but directories and regular files.
  age -d -i "$KEY" "$VERIFY" |
    tar --no-same-owner --no-same-permissions -xf - -C "$SCRATCH" MANIFEST .env ||
    die "备份文件里的 MANIFEST 和 .env 读不出来"
  domain=$(server_of "$SCRATCH")
  has_signing_key "$domain" "$SCRATCH/entries"
  has_directory_dump "$SCRATCH" "$SCRATCH/entries"
  sha=$(sha256sum "$VERIFY" | cut -d' ' -f1)
  echo "备份没有问题：$domain，$(manifest_value created "$(cat "$SCRATCH/MANIFEST")") 做的，$files 个文件"
  echo "  SHA-256 $sha"
}

# What a restore must not take from a backup as it is, whoever made it: other
# owners and groups than KNOWN_OWNERS and KNOWN_GROUPS (and this user's, for
# the tests), the set-uid, set-gid and sticky bits, and write access for anyone
# but the owner (a group such as nobody's has members). An unknown owner becomes
# root, with root's group; an unknown group, the group of the owner's number. A
# backup of an install with odd modes still restores.
tame() {
  local id
  local -a owners=() groups=()
  for id in $KNOWN_OWNERS "$(id -u)"; do owners+=(! -uid "$id"); done
  for id in $KNOWN_GROUPS "$(id -g)"; do groups+=(! -gid "$id"); done
  find "$1" -mindepth 1 \( "${owners[@]}" \) -exec chown 0:0 {} +
  for id in $KNOWN_OWNERS; do
    find "$1" -mindepth 1 -uid "$id" \( "${groups[@]}" \) -exec chgrp "$id" {} +
  done
  find "$1" -mindepth 1 -perm /7022 -exec chmod u-s,g-s,g-w,o-t,o-w {} +
}

# install.sh --restore: the backup, checked, unpacked into an empty directory
# with the owners and modes it was made with, and what came out checked again:
# the file is decrypted twice, and one that changed in between must not bring in
# what the first check did not see. Then what --verify checks, and tame. On a
# failure the directory is emptied. Until tame, a made-up backup's files are as
# its maker chose (set-uid root, directories of other users), so nobody but root
# may reach them: the directory, root's and safe_dir's, is made 0700 before
# anything is unpacked into it, also when someone runs --unpack by hand.
unpack() {
  [ -n "$INTO" ] && [ -d "$INTO" ] && [ -z "$(ls -A "$INTO")" ] ||
    die "--unpack 要用 --into 给出一个空目录" 2
  [ -n "$KEY" ] || die "--unpack 要用 --key 给出密钥" 2
  [ -r "$UNPACK" ] || die "读不到备份文件：$UNPACK" 2
  check_key "$KEY"
  local home=$HOME_DIR
  HOME_DIR=$(cd "$home" 2>/dev/null && pwd -P) || die "没有这个目录：$home" 2
  INTO=$(cd "$INTO" && pwd -P)
  safe_dir "$INTO" ||
    die "备份不能解开到 $INTO：$UNSAFE，root 以外的用户能在那里放下链接或者换掉目录，在解开的时候碰到备份里的文件。换一个只有 root 写得进去的空目录，比如用 mktemp -d 新建一个"
  chmod 0700 "$INTO"
  SCRATCH=$(mktemp -d)
  trap cleanup EXIT
  say "检查备份文件 $(basename "$UNPACK")"
  list "$KEY" "$UNPACK" "$SCRATCH/entries" >/dev/null
  say "解开备份文件"
  UNPACKING=$INTO
  age -d -i "$KEY" "$UNPACK" | tar --numeric-owner -xpf - -C "$INTO" ||
    die "解开备份文件时出错（见上面）：磁盘满了，或者文件在检查之后变了"
  entries_of_tree "$INTO" >"$SCRATCH/tree"
  check_entries <"$SCRATCH/tree" >/dev/null ||
    die "解开的备份和检查过的不一样：文件在检查之后变了"
  local domain
  domain=$(server_of "$INTO")
  has_signing_key "$domain" "$SCRATCH/tree"
  has_directory_dump "$INTO" "$SCRATCH/tree"
  tame "$INTO"
  UNPACKING=""
}

# ---- Making a backup ---------------------------------------------------------------

STAGE=""
PARTIAL=""
SCRATCH=""
# The databases that start_database has started, to be stopped again.
STARTED=()
UNPACKING=""
UNSAFE=""

cleanup() {
  if [ -n "$STAGE" ]; then rm -rf "$STAGE"; fi
  if [ -n "$PARTIAL" ]; then rm -f "$PARTIAL"; fi
  if [ -n "$SCRATCH" ]; then rm -rf "$SCRATCH"; fi
  if [ -n "$UNPACKING" ]; then find "$UNPACKING" -mindepth 1 -delete 2>/dev/null || true; fi
  if [ "${#STARTED[@]}" -gt 0 ]; then compose stop "${STARTED[@]}" >/dev/null 2>&1 || true; fi
}

# safe_dir DIR: nobody but root (the user running this) can put anything into
# DIR, a canonical path, or put another directory in its place, so that no link
# planted there makes root write over another file or reach into what it
# unpacks. DIR and the directories above it belong to root, and only their
# owner can write to them; above DIR, one that others can write to is fine when
# only owners may rename and delete in it (the sticky bit, as on /tmp). The walk
# up stops where DIR's path meets the install's, at HOME_DIR or a directory
# above it: whoever can change one of those can change the install itself
# (compose.yaml, which root runs; the public key backups are made for), so a
# backup cannot be safer than the install, and an install below a directory of
# its operator's account, say, is backed up. Otherwise returns 1, with UNSAFE
# naming the first directory that fails.
safe_dir() {
  local path=$1 me owner mode
  me=$(id -u)
  while :; do
    read -r owner mode <<<"$(stat -c '%u %a' -- "$path")"
    if { [ "$owner" != 0 ] && [ "$owner" != "$me" ]; } ||
      { ((8#$mode & 8#022)) && { [ "$path" = "$1" ] || ! ((8#$mode & 8#1000)); }; }; then
      UNSAFE="$path 的属主是 $owner、权限是 $mode"
      return 1
    fi
    path=$(dirname "$path")
    ! on_home_path "$path" || return 0
  done
}

# on_home_path DIR: DIR is HOME_DIR or a directory above it (/ always is).
on_home_path() {
  [ "$1" = / ] || [ "$1" = "$HOME_DIR" ] || [[ $HOME_DIR == "$1"/* ]]
}

# One backup at a time: cron and the backup before an upgrade can meet.
take_lock() {
  exec 9>"$1/.lock"
  if ! flock -n 9; then
    say "另一个备份正在进行，等它做完"
    flock -w "$LOCK_WAIT" 9 || die "等了 $((LOCK_WAIT / 60)) 分钟，另一个备份还没有做完（$1/.lock）"
  fi
}

# What a run that was cut off left: the plain dump in its staging directory and
# the half-written file (mktemp's six characters). Only under the lock, when no
# other run is going on; whatever lies under such a name, never followed.
clear_leftovers() {
  local -a stages partials
  mapfile -t stages < <(find "$1" -mindepth 1 -maxdepth 1 -type d -name '.stage.*')
  mapfile -t partials < <(find "$DEST" -mindepth 1 -maxdepth 1 ! -type d \
    -name ".usir-backup-$DOMAIN-??????.partial")
  if [ "${#stages[@]}" -gt 0 ] || [ "${#partials[@]}" -gt 0 ]; then
    say "清掉上次没有做完的备份留下的临时文件"
    rm -rf "${stages[@]}" "${partials[@]}"
  fi
}

psql_value() {
  compose exec -T db psql -U synapse -d synapse -Atc "$1"
}

# The same, asked of the directory's database.
directory_psql_value() {
  compose exec -T directory-db psql -U postgres -d directory -Atc "$1"
}

# start_database SERVICE NAME
start_database() {
  if [ -n "$(compose ps -q --status running "$1" 2>/dev/null)" ]; then
    return 0
  fi
  say "${2}没有在运行：先启动它，备份完再停下"
  STARTED+=("$1")
  compose up -d --wait --wait-timeout 300 "$1" >/dev/null 2>&1 ||
    die "${2}启动不了：cd $HOME_DIR && docker compose logs $1"
}

free_kb() {
  df -Pk "$1" | awk 'NR == 2 {print $4}'
}

# need_space DIR KIB WHAT: KIB and MARGIN_KB free on the disk of DIR. A disk
# that the database is on must not fill up.
need_space() {
  local free
  free=$(free_kb "$1")
  [ "$free" -ge $(($2 + MARGIN_KB)) ] ||
    die "$1 所在的磁盘只剩 $((free / 1024)) MB。$3要 $(($2 / 1024)) MB，另外要留 $((MARGIN_KB / 1024)) MB，不然数据库会写不进去。清出空间，或者用 --to 写到别的磁盘"
}

# Before the dumps: the size of the tables without their indexes, more than the
# compressed dump in practice; the real size is checked again after it.
check_room_for_dump() {
  local kb more=0 size="SELECT (coalesce(sum(pg_table_size(c.oid)), 0) / 1024)::bigint
    FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE c.relkind IN ('r', 'm') AND n.nspname NOT IN ('pg_catalog', 'information_schema')"
  kb=$(psql_value "$size") || die "读不到数据库的大小"
  if [ -n "$DIRECTORY" ]; then
    more=$(directory_psql_value "$size") || die "读不到社群目录的数据库的大小"
  fi
  [[ $kb =~ ^[0-9]+$ && $more =~ ^[0-9]+$ ]] || die "读不到数据库的大小"
  need_space "$1" $((kb + more)) "数据库的导出"
}

write_manifest() {
  local version format=$FORMAT
  version=$(psql_value 'SHOW server_version') || die "读不到数据库的版本"
  if [ -n "$DIRECTORY$SITE" ]; then format=$FORMAT_OFFICIAL; fi
  {
    echo "format=$format"
    echo "domain=$DOMAIN"
    echo "revision=$(setting USIR_REVISION)"
    echo "created=$CREATED"
    echo "postgres=$version"
  } >"$1"
}

# Without the devices' one-time keys, as Synapse's documentation of backups says:
# each is handed out once, and a restored server would hand out again those used
# since the backup, which nobody can decrypt with any more. The devices upload
# new ones when they see that the server has none; until then it hands out
# their fallback keys, which are in the backup.
dump_database() {
  say "导出数据库"
  compose exec -T db pg_dump -U synapse -d synapse --format=custom \
    --exclude-table-data=e2e_one_time_keys_json >"$1" ||
    die "数据库导出失败：cd $HOME_DIR && docker compose logs db"
  [ -s "$1" ] || die "数据库导出是空的"
}

# The community directory's, all of it: besides the listings, the reports that wait for a
# decision and what the operator has decided so far.
dump_directory() {
  say "导出社群目录的数据库"
  compose exec -T directory-db pg_dump -U postgres -d directory --format=custom >"$1" ||
    die "社群目录的数据库导出失败：cd $HOME_DIR && docker compose logs directory-db"
  [ -s "$1" ] || die "社群目录的数据库导出是空的"
}

# What of the install goes into a backup, after MANIFEST and the dumps.
set_parts() {
  PARTS=(.env secrets data/synapse data/caddy)
  if [ -e "$HOME_DIR/.first-invites-issued" ]; then PARTS+=(.first-invites-issued); fi
  # There from the first time that the website could be built.
  if [ -n "$SITE" ] && [ -e "$HOME_DIR/data/site/given" ]; then PARTS+=(data/site/given); fi
}

# What goes into a backup is what --unpack takes (check_entries): directories
# and regular files. A symbolic link (data kept on another disk and linked into
# place, say), a FIFO or a device file stops the backup here, before the dump,
# instead of the restore; tar leaves sockets out by itself, and hard links go
# in as copies (--hard-dereference in archive).
check_parts() {
  local part shown
  local -a odd
  for part in "${PARTS[@]}"; do
    [ -e "$HOME_DIR/$part" ] || [ -L "$HOME_DIR/$part" ] ||
      die "$HOME_DIR/$part 不见了，做不出完整的备份：先运行一次 sudo usir-admin upgrade。它在另一块磁盘上（它上面的目录是指向那块磁盘的链接）时，先看那块磁盘挂上了没有"
  done
  mapfile -t odd < <(cd "$HOME_DIR" && find "${PARTS[@]}" -path 'secrets/backup_key*' -prune -o \
    ! -type d ! -type f ! -type s -print0 | one_per_line)
  [ "${#odd[@]}" -gt 0 ] || return 0
  shown=$(printf '%s、' "${odd[@]:0:5}")
  die "这些不是目录或普通文件，进不了备份，恢复时也会被拒绝：${shown%、}（共 ${#odd[@]} 个，在 $HOME_DIR 里）。数据放在别的磁盘上时，把那块磁盘挂载到这个位置（mount，或者 mount --bind），不要用符号链接"
}

# The archive on standard output: MANIFEST and the dumps from STAGE first, then
# PARTS of the install, without the backup key or a copy of it beside it. What
# went in is listed in STAGE/listing, the way `tar -tv` lists it. A socket is
# left out without tar's "socket ignored", which cron would mail every night:
# check_parts lets nothing else through that tar ignores.
archive() {
  tar --numeric-owner --hard-dereference --warning=no-file-ignored --anchored \
    --exclude='secrets/backup_key*' -c -vv --index-file="$STAGE/listing" -f - \
    -C "$STAGE" MANIFEST db.dump ${DIRECTORY:+directory.dump} -C "$HOME_DIR" "${PARTS[@]}"
}

write_archive() {
  local out=$1 tar_status age_status
  say "打包并加密"
  set +e
  archive | age -R "$RECIPIENTS" >"$out"
  tar_status=${PIPESTATUS[0]} age_status=${PIPESTATUS[1]}
  set -e
  [ "$age_status" = 0 ] || die "加密失败"
  # 1: a file changed while it was read, an upload say. The dump taken before
  # is what the server comes back to, so that is only a note.
  case $tar_status in
    0) ;;
    1) warn "有文件在打包时变了（比如正在上传的文件）。恢复后以导出数据库的那一刻为准" ;;
    *) die "打包失败" ;;
  esac
  # By the rule of --unpack, so that no backup the restore would refuse counts
  # as made: the install may have changed since check_parts, and a data disk
  # that is not mounted leaves the server's signing key out.
  entries_of_listing <"$STAGE/listing" >"$STAGE/entries"
  check_entries <"$STAGE/entries" >/dev/null ||
    die "打出来的备份恢复时会被拒绝（见上面），没有留下它：打包时进来了链接、特殊文件或者别的路径"
  has_signing_key "$DOMAIN" "$STAGE/entries"
  has_directory_dump "$HOME_DIR" "$STAGE/entries"
}

# backups_in DIR: the backups of this server there, oldest first, by the time in their names.
backups_in() {
  find "$1" -maxdepth 1 -type f -name 'usir-backup-*.tar.age' -printf '%f\n' |
    grep -E "^usir-backup-${DOMAIN//./\\.}-[0-9]{8}T[0-9]{6}Z\\.tar\\.age\$" | sort
}

# With a new backup made, the old ones go: all but the newest KEEP in DEST and, wherever the
# new one went, those that install.sh made before upgrades BEFORE_UPGRADE_DAYS ago or
# earlier, the last one too. By then nobody goes back to the version before, and what people
# have deleted since is still in them.
prune() {
  local upgrades=$HOME_DIR/backups/before-upgrade i oldest
  local -a backups
  if [ -n "$KEEP" ]; then
    mapfile -t backups < <(backups_in "$DEST")
    for ((i = 0; i < ${#backups[@]} - KEEP; i++)); do
      rm -f "${DEST:?}/${backups[i]}"
      say "删掉较早的备份 ${backups[i]}"
    done
  fi
  [ -d "$upgrades" ] || return 0
  upgrades=$(cd "$upgrades" && pwd -P)
  if ! safe_dir "$upgrades"; then
    warn "没有清理 $upgrades 里升级前的旧备份：$UNSAFE，root 以外的用户能换掉它"
    return 0
  fi
  oldest=usir-backup-$DOMAIN-$(date -u -d "$BEFORE_UPGRADE_DAYS days ago" +%Y%m%dT%H%M%SZ).tar.age
  mapfile -t backups < <(backups_in "$upgrades")
  for i in "${!backups[@]}"; do
    [[ ${backups[i]} < $oldest ]] || break
    rm -f "${upgrades:?}/${backups[i]}"
    say "删掉升级前的备份 ${backups[i]}：满 $BEFORE_UPGRADE_DAYS 天了"
  done
}

# note NAME SECONDS: when the last backup is from ("backup"), or the last that is stored
# away from here ("backup_copy"), for the backend's overview and the letters to the operator,
# which say when there was none for days (usir_synapse/governance/condition.py). It is made
# by now: without the table, on a server older than it, or without the database, this is
# only a note.
note() {
  psql_value "INSERT INTO usir_governance_meta (name, value)
    VALUES ('$1', '{\"made_ts\": ${2}000}')
    ON CONFLICT (name) DO UPDATE SET value = excluded.value" >/dev/null ||
    warn "做是做好了，只是没有记进数据库（见上面）：后台和给运营者的邮件不知道有这一次"
}

# ---- A copy away from this machine -----------------------------------------------

# The host of the cloud storage that install.sh --backup-copy-url set up, "" without one.
copy_host() {
  local url
  url=$(setting USIR_BACKUP_COPY_URL)
  url=${url#https://}
  printf '%s' "${url%%/*}"
}

# copy_tool COMMAND [OPTION]...: copy_backup.py, with these options for its container. It
# gets the storage's key as a file, and of this server no more than it needs.
copy_tool() {
  local command=$1 keep secret=/run/usir/backup_copy_secret
  shift
  keep=$(setting USIR_BACKUP_COPY_KEEP)
  keep=${keep:-$(setting USIR_BACKUP_KEEP)}
  docker run --rm --pull never --network host --read-only --cap-drop ALL \
    --security-opt no-new-privileges:true --user 0:0 "$@" \
    --mount "type=bind,source=$HOME_DIR/secrets/backup_copy_secret,target=$secret,readonly" \
    --mount "type=bind,source=$here/copy_backup.py,target=/copy_backup.py,readonly" \
    --env "USIR_COPY_URL=$(setting USIR_BACKUP_COPY_URL)" \
    --env "USIR_COPY_REGION=$(setting USIR_BACKUP_COPY_REGION)" \
    --env "USIR_COPY_KEY_ID=$(setting USIR_BACKUP_COPY_KEY_ID)" \
    --env "USIR_COPY_DOMAIN=$(setting USIR_DOMAIN)" \
    --env "USIR_COPY_KEEP=${keep:-7}" \
    --entrypoint python "$(setting USIR_SYNAPSE_IMAGE)" -I /copy_backup.py "$command" </dev/null
}

# copy_away SECONDS: the backups in DEST, the newest from then, go to the cloud storage as
# well, those too that did not get there before. The name lets no two do that at a time.
copy_away() {
  local name=usir-backup-copy
  say "再存一份到 $(copy_host)"
  if [ "$(docker container inspect -f '{{.State.Running}}' "$name" 2>/dev/null)" = true ]; then
    warn "上一次的还没有存完。这一个等下次备份的时候再存过去"
    return "$NOT_COPIED"
  fi
  # What is left of one in the middle of which the machine went down.
  docker rm -f "$name" >/dev/null 2>&1 || true
  if copy_tool send --name "$name" --mount "type=bind,source=$DEST,target=/backups,readonly"; then
    note backup_copy "$1"
    return
  fi
  warn "备份做好了，只是没有存到那里去，原因见上面。下次备份的时候再存过去"
  return "$NOT_COPIED"
}

backup() {
  # A restore stopped half way: the files of the backup, an empty database
  # (start_database would make one). A backup of that would verify, hold no
  # data, and push real ones out with --keep.
  [ ! -e "$HOME_DIR/$RESTORE_MARK" ] ||
    die "$HOME_DIR 里上次从备份恢复还没有做完（有 $RESTORE_MARK），数据库还没有恢复，现在做的备份里没有数据。先把恢复做完：用同样的 install.sh --restore 和 --backup-key 再运行一次，然后再备份" 2
  DOMAIN=$(setting USIR_DOMAIN)
  [ -n "$DOMAIN" ] || die "$HOME_DIR/.env 里没有服务器名"
  # The names of the community directory and the website, "" where the server has none.
  DIRECTORY=$(setting USIR_DIRECTORY_DOMAIN)
  SITE=$(setting USIR_SITE_DOMAIN)
  RECIPIENTS=$HOME_DIR/secrets/backup_recipient
  [ -s "$RECIPIENTS" ] || die "没有备份用的公钥 $RECIPIENTS：先运行一次 sudo usir-admin upgrade"
  local own=$HOME_DIR/backups
  install -d -m 0700 "$own"
  own=$(cd "$own" && pwd -P)
  safe_dir "$own" ||
    die "备份的目录 $own 不能用：$UNSAFE，root 以外的用户能在那里放下链接或者换掉目录，让备份改写别的文件。改成只有 root 写得进去：chown root: 目录 && chmod go-w 目录"
  DEST=${DEST:-$own}
  [[ $DEST == /* ]] || DEST=$PWD/$DEST
  # A directory of the operator's keeps its mode; the backups in it are root's.
  [ -d "$DEST" ] || install -d -m 0700 "$DEST"
  DEST=$(cd "$DEST" && pwd -P)
  [ "$DEST" = "$own" ] || safe_dir "$DEST" ||
    die "备份不能写到 $DEST：$UNSAFE，root 以外的用户能在那里放下链接或者换掉目录，让备份改写别的文件。换一个只有 root 写得进去的目录（chown root: 目录 && chmod go-w 目录），或者先备份到默认的 $own 再复制过去"
  take_lock "$own"
  trap cleanup EXIT
  clear_leftovers "$own"
  set_parts
  check_parts
  start_database db 数据库
  if [ -n "$DIRECTORY" ]; then start_database directory-db 社群目录的数据库; fi
  local now name dump_kb files_kb sha
  now=$(date -u +%s)
  CREATED=$(date -u -d "@$now" +%Y-%m-%dT%H:%M:%SZ)
  name=usir-backup-$DOMAIN-$(date -u -d "@$now" +%Y%m%dT%H%M%SZ).tar.age
  [ ! -e "$DEST/$name" ] && [ ! -L "$DEST/$name" ] ||
    die "$DEST/$name 已经有了：同一秒里只能做一个备份"
  check_room_for_dump "$own"
  STAGE=$(mktemp -d "$own/.stage.XXXXXX")
  write_manifest "$STAGE/MANIFEST"
  dump_database "$STAGE/db.dump"
  if [ -n "$DIRECTORY" ]; then dump_directory "$STAGE/directory.dump"; fi
  dump_kb=$(du -ck "$STAGE"/*.dump | tail -n 1 | cut -f1)
  # -l: a hard link goes in as a copy and takes room as one.
  files_kb=$(cd "$HOME_DIR" && du -skl "${PARTS[@]}" | awk '{s += $1} END {print s + 0}')
  need_space "$DEST" $((dump_kb + files_kb)) "这次备份"
  # A new file, root's only (0600), under a name nobody knows in advance.
  PARTIAL=$(mktemp "$DEST/.usir-backup-$DOMAIN-XXXXXX.partial")
  write_archive "$PARTIAL"
  mv -T "$PARTIAL" "$DEST/$name"
  PARTIAL=""
  note backup "$now"
  rm -rf "$STAGE"
  STAGE=""
  prune
  sha=$(sha256sum "$DEST/$name" | cut -d' ' -f1)
  echo
  echo "备份写好了：$DEST/$name（$(du -h "$DEST/$name" | cut -f1)）"
  echo "  SHA-256 $sha"
  echo "  只有 $HOME_DIR/secrets/backup_key 解得开。这个密钥不在备份里，恢复时要用：另外存一份，比如存进密码管理器"
  echo "  恢复：install.sh --restore <备份> --backup-key <密钥>"
  if [ "$DEST" != "$own" ] || [ -z "$(copy_host)" ]; then
    echo "  请把备份复制到另一台机器上或者离线保存，复制后用 sha256sum 对照上面的 SHA-256"
    return
  fi
  # That can take hours, for which no other backup has to wait. But a database that this one
  # has started is stopped when it ends.
  [ "${#STARTED[@]}" -gt 0 ] || exec 9>&-
  copy_away "$now"
}

main() {
  parse_args "$@"
  command -v age >/dev/null && command -v age-keygen >/dev/null ||
    die "缺少 age：apt-get install age（install.sh 会装上它）"
  if [ -n "$VERIFY" ]; then
    verify
    return
  fi
  [ "$(id -u)" = 0 ] || die "要用 root 运行：sudo $0" 2
  if [ -n "$UNPACK" ]; then
    unpack
    return
  fi
  command -v flock >/dev/null || die "缺少命令 flock（util-linux）"
  installed_home
  if [ "$COPY_CHECK" = 1 ]; then
    [ -n "$(copy_host)" ] || die "没有设置过云存储（install.sh --backup-copy-url）" 2
    copy_tool check
    return
  fi
  backup
}

main "$@"
