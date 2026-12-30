#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Builds the website of the official server and puts it in place
# (docs/adr/0025-official-website.md). install.sh installs this as
# <USIR_HOME>/bin/publish-site and runs it every time; an operator runs it, as root, when
# the app has a new version or a text has changed:
#
#   publish-site --android-release release.json --android-package usir-1.0.0.apk
#   publish-site --app-store-id 1234567890 --google-play yes
#   publish-site --text usir/web/site/content
#   publish-site --facts facts.json
#
# Nothing is downloaded. The pages and their scripts come from the image that install.sh
# has made of this version's source (web/site/Dockerfile). It runs without network, as
# nobody, and gets only what it builds from. The build checks what it is given
# (web/site/tools/): the list of Android versions must be signed with the key for that and
# the package be the one it names, and neither a text nor a fact in one can hold a script.
#
# What is given here is kept in <USIR_HOME>/data/site/given, for every later build, also of
# another version, and is in the backups; an empty value takes it away. It is on the
# website, so none of it is secret.
#
# The pages go to data/site/www/<time>, and the ingress proxy serves the one that the link
# "current" there names: a visitor gets the old website or the new one. When something
# fails, both what was given before and the website stay as they were.

set -euo pipefail

# The ingress proxy and the build read the files as other users.
umask 022
# Whatever language the machine is set to (install.sh says why).
export LC_ALL=C.UTF-8

# The texts that can be given: all but the guide for people with a server of their own,
# which has to fit the scripts of this version.
TEXTS="home help announcements rules privacy appeals child-safety"
# Who the build runs as, in the image too.
NOBODY=65534
# How long a run waits for another one to finish, in seconds.
LOCK_WAIT=300
# What has to be free on the disk before it starts, in MB: several times what the pages and
# the copies of the app's package take. The databases are on the same disk.
FREE_MB=1024

usage() {
  cat <<'EOF'
用法：sudo /opt/usir/bin/publish-site [选项]

重新构建这台服务器上的官网，再换上去。没有选项时用以前给过的东西再构建一次。给过的都记着，
以后升级也一直用；给空的值（""）就去掉。什么也不下载，没有构建成的话官网还是原来的。

  --android-release FILE  安卓版本的清单，要用发布密钥签过名。和下面一个一起给
  --android-package FILE  清单指着的安装包
  --app-store-id ID       App 在 App Store 里的编号，一串数字
  --google-play yes|no    App 有没有在 Google Play 上架
  --facts FILE            写在几页文字里的事实：以谁的名义、在哪个国家或地区、联系的邮箱、用了哪些公司、
                          从哪天起。FILE 是填好的 web/site/content/facts.json。没有给过的，或者还有
                          哪一样写着“待定”的，有它的那几页是草稿
  --text DIR              几页的文字：首页、帮助和联系、公告、使用规则、隐私说明、封号的理由和申诉、
                          儿童安全标准。DIR 和仓库的 web/site/content 一样，里面有 zh/ 和 en/。
                          和这一版自带的不同的才留下
  -h, --help              显示这段说明
EOF
}

say() { printf '==> %s\n' "$*"; }
die() {
  printf '错误：%s\n' "$1" >&2
  exit "${2:-1}"
}

declare -A ARG=()

parse_args() {
  while [ $# -gt 0 ]; do
    case $1 in
      --android-release | --android-package | --app-store-id | --google-play | --facts | --text)
        [ $# -ge 2 ] || die "$1 后面要跟一个值" 2
        ARG[$1]=$2
        shift 2
        ;;
      -h | --help)
        usage
        exit 0
        ;;
      *)
        usage >&2
        die "不认识的选项：$1" 2
        ;;
    esac
  done
  # Both files, or both empty, or neither of the two options.
  [ "${ARG[--android-release]+set}${ARG[--android-release]:+file}" = \
    "${ARG[--android-package]+set}${ARG[--android-package]:+file}" ] ||
    die "--android-release 和 --android-package 要一起给" 2
  [[ ${ARG[--app-store-id]-} =~ ^[0-9]*$ ]] ||
    die "--app-store-id 是一串数字：${ARG[--app-store-id]}" 2
  case ${ARG[--google-play]-} in
    "" | yes | no) ;;
    *) die "--google-play 只能是 yes 或 no" 2 ;;
  esac
}

# value FILE NAME: written there as NAME='value'.
value() {
  [ -r "$1" ] || return 0
  sed -n "s/^$2='\\(.*\\)'\$/\\1/p" "$1" | tail -n 1
}

# The build's container, with the options and the command given. It needs 100 MB and the
# size of the app's package; one that wants far more is stopped, not the server.
builder() {
  docker run --rm --network none --read-only --cap-drop ALL --memory 1g \
    --security-opt no-new-privileges:true --user "$NOBODY:$NOBODY" "$@"
}

STAGE=""
cleanup() {
  if [ -n "$STAGE" ]; then rm -rf "${STAGE:?}"; fi
}

# take FILE TO
take() {
  [ -f "$1" ] && [ -r "$1" ] || die "读不到 $1"
  install -D -m 0644 -- "$1" "$2"
}

# take_texts DIR TO: each of TEXTS that is there, in both languages.
take_texts() {
  local name
  for name in $TEXTS; do
    if [ ! -e "$1/zh/$name.md" ] && [ ! -e "$1/en/$name.md" ]; then continue; fi
    take "$1/zh/$name.md" "$2/zh/$name.md"
    take "$1/en/$name.md" "$2/en/$name.md"
  done
  [ -d "$2" ] || die "$1 里没有官网的文字：要有 zh/ 和 en/，里面是 ${TEXTS// /.md、}.md"
}

# take_given: STAGE/given is what was given before, with what is given now in its place.
take_given() {
  local new=$STAGE/given store play
  # Links instead of copies: the package is large, and nothing here writes into a file.
  if [ -d "$GIVEN" ]; then cp -al "$GIVEN" "$new"; else mkdir "$new"; fi
  store=$(value "$GIVEN/settings" APP_STORE_ID)
  play=$(value "$GIVEN/settings" GOOGLE_PLAY)
  rm -f "${new:?}/settings"
  printf "APP_STORE_ID='%s'\nGOOGLE_PLAY='%s'\n" "${ARG[--app-store-id]-$store}" \
    "${ARG[--google-play]-$play}" >"$new/settings"
  if [ -n "${ARG[--android-release]+set}" ]; then
    rm -rf "${new:?}/android"
    if [ -n "${ARG[--android-release]}" ]; then
      take "${ARG[--android-release]}" "$new/android/release.json"
      take "${ARG[--android-package]}" "$new/android/package.apk"
    fi
  fi
  if [ -n "${ARG[--facts]+set}" ]; then
    rm -f "${new:?}/facts.json"
    if [ -n "${ARG[--facts]}" ]; then take "${ARG[--facts]}" "$new/facts.json"; fi
  fi
  if [ -n "${ARG[--text]+set}" ]; then
    rm -rf "${new:?}/text"
    if [ -n "${ARG[--text]}" ]; then take_texts "${ARG[--text]}" "$new/text"; fi
  fi
}

# A given text that this version has too is not kept, so that what a later version says
# there shows. OTHER_TEXTS are the rest.
OTHER_TEXTS=()

drop_own_texts() {
  local text=$STAGE/given/text own=$STAGE/own file
  [ -d "$text" ] || return 0
  mkdir "$own"
  builder --entrypoint tar "$IMAGE" -C content -c . | tar -x --no-same-owner -C "$own" ||
    die "官网自带的文字读不出来（镜像 $IMAGE）"
  while read -r file; do
    if cmp -s "$text/$file" "$own/$file"; then
      rm "${text:?}/${file:?}"
    else
      OTHER_TEXTS+=("$file")
    fi
  done < <(cd "$text" && find . -type f -printf '%P\n' | sort)
  find "${text:?}" -depth -type d -empty -delete
}

build() {
  local given=$STAGE/given play file
  local -a options=(-v "$STAGE/out:/out" -e "USIR_SITE_SERVER_NAME=$DOMAIN")
  options+=(-e "USIR_SITE_GOOGLE_CLIENT_ID=$(value "$HOME_DIR/.env" USIR_SITE_GOOGLE_CLIENT_ID)")
  options+=(-e "USIR_SITE_APPLE_CLIENT_ID=$(value "$HOME_DIR/.env" USIR_SITE_APPLE_CLIENT_ID)")
  options+=(-e "USIR_SITE_APP_STORE_ID=$(value "$given/settings" APP_STORE_ID)")
  play=$(value "$given/settings" GOOGLE_PLAY)
  options+=(-e "USIR_SITE_GOOGLE_PLAY=${play#no}")
  if [ -d "$given/android" ]; then
    options+=(-v "$given/android:/given:ro" -e USIR_SITE_ANDROID_RELEASE=/given/release.json)
    options+=(-e USIR_SITE_ANDROID_PACKAGE=/given/package.apk)
  fi
  # Which release this is, when the project has signed it: the guide for people with a
  # server of their own says what install.sh of it has to be.
  if [ -f "$HOME_DIR/signed-release.json" ]; then
    options+=(-v "$HOME_DIR/signed-release.json:/release.json:ro")
    options+=(-e USIR_SITE_SERVER_RELEASE=/release.json)
  fi
  if [ -f "$given/facts.json" ]; then
    options+=(-v "$given/facts.json:/src/site/content/facts.json:ro")
  fi
  for file in "${OTHER_TEXTS[@]}"; do
    options+=(-v "$given/text/$file:/src/site/content/$file:ro")
  done
  mkdir -m 0700 "$STAGE/out"
  chown "$NOBODY:$NOBODY" "$STAGE/out"
  builder "${options[@]}" "$IMAGE" >/dev/null || die "官网没有构建成，原因见上面。官网还是原来的"
  # Whatever the build made is served as it is: a link in it could lead the ingress proxy
  # to its own keys.
  [ -z "$(find "$STAGE/out/site" ! -type f ! -type d -print -quit)" ] ||
    die "构建出来的不全是文件，没有换上去。官网还是原来的"
  [ -s "$STAGE/out/site/index.html" ] && [ -s "$STAGE/out/site/404.html" ] ||
    die "构建出来的不完整，没有换上去。官网还是原来的"
  chown -R 0:0 "$STAGE/out/site"
  chmod -R u=rwX,go=rX "$STAGE/out/site"
}

# What was given counts from now on.
keep_given() {
  rm -rf "${GIVEN:?}.old"
  if [ -d "$GIVEN" ]; then mv -T "$GIVEN" "$GIVEN.old"; fi
  mv -T "$STAGE/given" "$GIVEN"
  rm -rf "${GIVEN:?}.old"
}

# switch OLD: the new pages in place of those in www/OLD, which stay until the next time.
switch() {
  local new
  new=$(date -u +%Y%m%dT%H%M%SZ)
  while [ -e "$WWW/$new" ]; do new+=+; done
  mv -T "$STAGE/out/site" "$WWW/$new"
  ln -sfn "$new" "$WWW/.next"
  mv -T "$WWW/.next" "$WWW/current"
  find "${WWW:?}" -mindepth 1 -maxdepth 1 ! -name current ! -name "$new" ! -name "${1:-$new}" \
    -exec rm -rf {} +
}

# changed OLD NEW: the addresses whose file is not the same in the two directories.
changed() {
  local file
  { (cd "$1" && find . -type f -printf '%P\n') && (cd "$2" && find . -type f -printf '%P\n'); } |
    sort -u | while read -r file; do
    if ! cmp -s "$1/$file" "$2/$file"; then
      file=${file%.html}
      case $file in index | en/index) file=${file%index} ;; esac
      echo "/$file"
    fi
  done | LC_ALL=C sort
}

# drafts DIR: the addresses of the pages there that say that they are not finished.
drafts() {
  local file
  (cd "$1" && grep -rl --include='*.html' 'class="draft"' .) | while read -r file; do
    file=${file#./}
    echo "/${file%.html}"
  done | LC_ALL=C sort
}

publish() {
  local old pages free
  free=$(df -Pm "$WWW" | awk 'NR == 2 {print $4}')
  [ "$free" -ge "$FREE_MB" ] ||
    die "$WWW 所在的磁盘只剩 $free MB，要有 $FREE_MB MB 才动手，免得写满它。官网还是原来的"
  old=$(readlink "$WWW/current" || true)
  if [ -n "$old" ] && [ ! -d "$WWW/$old" ]; then old=""; fi
  take_given
  drop_own_texts
  build
  if [ -n "$old" ]; then
    mapfile -t pages < <(changed "$WWW/$old" "$STAGE/out/site")
  else
    pages=(/)
  fi
  keep_given
  if [ "${#pages[@]}" = 0 ]; then
    say "官网没有变化：https://$SITE_DOMAIN/"
  else
    switch "$old"
    say "官网更新了：https://$SITE_DOMAIN/"
    if [ -n "$old" ]; then echo "  变了的地址：${pages[*]}"; fi
  fi
  mapfile -t pages < <(drafts "$WWW/current")
  if [ "${#pages[@]}" -gt 0 ]; then
    echo "  注明是草稿的：${pages[*]}"
    echo "  里面还没有定的，比如以谁的名义、联系的邮箱，用 --facts 填"
  fi
  if [ "${#OTHER_TEXTS[@]}" -gt 0 ]; then
    echo "  这些文字是用 --text 给的，和这一版自带的不同：${OTHER_TEXTS[*]}"
    echo "  要换回自带的：$HOME_DIR/bin/publish-site --text \"\""
  fi
}

main() {
  parse_args "$@"
  [ "$(id -u)" = 0 ] || die "要用 root 运行：sudo $0" 2
  HOME_DIR=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)
  [ -r "$HOME_DIR/.env" ] || die "$HOME_DIR 里没有装好的 U社 服务器" 2
  DOMAIN=$(value "$HOME_DIR/.env" USIR_DOMAIN)
  SITE_DOMAIN=$(value "$HOME_DIR/.env" USIR_SITE_DOMAIN)
  IMAGE=$(value "$HOME_DIR/.env" USIR_SITE_IMAGE)
  [ -n "$SITE_DOMAIN" ] || die "这台服务器上没有官网。装上：sudo usir-admin upgrade --site-domain <域名>" 2
  docker image inspect "$IMAGE" >/dev/null 2>&1 ||
    die "这台机器上没有构建官网用的镜像${IMAGE:+ $IMAGE}：再运行一次 sudo usir-admin upgrade"
  local site=$HOME_DIR/data/site
  GIVEN=$site/given WWW=$site/www
  exec 9>"$site/.lock"
  flock -w "$LOCK_WAIT" 9 ||
    die "等了 $((LOCK_WAIT / 60)) 分钟，另一个 publish-site 还没有做完"
  trap cleanup EXIT
  # What a run that was cut off left.
  find "${site:?}" -mindepth 1 -maxdepth 1 -name '.stage.*' -exec rm -rf {} +
  if [ ! -e "$GIVEN" ] && [ -d "$GIVEN.old" ]; then mv -T "$GIVEN.old" "$GIVEN"; fi
  STAGE=$(mktemp -d "$site/.stage.XXXXXX")
  publish
}

main "$@"
