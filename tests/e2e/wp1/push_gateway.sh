#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# The push gateway of the official server (docs/adr/0012-push-gateway.md) on an
# installed test server, such as the one of the CI job "server / install":
#
#   sudo bash tests/e2e/wp1/push_gateway.sh [HOME_DIR]
#
# 1. install.sh --push-domain turns it on in the installed server, with a made-up
#    Apple key. The gateway takes the configuration and knows the app on every
#    platform (the installer's self-check). Android goes to Google's push service
#    as web push, with the gateway's own VAPID key and no Firebase (ADR 0027).
#    Nothing is sent to a phone: that part needs a real phone, and Apple a real key.
#    It trusts the root certificates that Synapse trusts, not those of its own image.
# 2. push_gateway.py, in a container on the gateway's network, is a homeserver
#    somewhere else and the push service of a UnifiedPush distributor, and
#    checks what arrives and what does not.
# 3. The logs of the gateway and the ingress proxy say that a push service
#    failed, and hold none of the IDs, push keys and addresses used in 2.
# 4. install.sh --push-domain "" turns it off again: no container, no network,
#    no port, no site, and of its keys only the VAPID key is kept.
#
# HOME_DIR (default /tmp/usir-install) must be a test server.

set -euo pipefail

home=${1:-/tmp/usir-install}
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
install=$root/server/deploy/install.sh
service=push-service.test
work=$(mktemp -d /tmp/usir-push.XXXXXX)
trap 'rm -rf "$work"' EXIT

pass() { printf '通过  %s\n' "$*"; }
fail() {
  printf '没通过 %s\n' "$*" >&2
  exit 1
}

compose() {
  docker compose --project-directory "$home" -f "$home/compose.yaml" "$@"
}

setting() {
  sed -n "s/^$1='\\(.*\\)'\$/\\1/p" "$home/.env" | tail -n 1
}

[ "$(id -u)" = 0 ] || fail "要用 root 运行"
[ -x "$home/bin/selfcheck" ] || fail "$home 里没有装好的服务器"
domain=$(setting USIR_DOMAIN)
[ "$(setting USIR_TLS)" = internal ] && [[ $domain == *.test ]] ||
  fail "$home 不像是测试用的服务器（--tls internal，服务器名在 .test 下）：这个脚本会改它的设置，不能对着真的服务器跑"
push=push.$domain

# ---- 1. on ------------------------------------------------------------------------
openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$work/apns.p8" 2>/dev/null
bash "$install" --home "$home" --no-backup --push-domain "$push" --push-endpoints "$service:8080" \
  --push-apns-key-file "$work/apns.p8" \
  --push-apns-key-id AAAAAAAAAA --push-apns-team-id BBBBBBBBBB >"$work/on.log" 2>&1 ||
  { tail -n 40 "$work/on.log" >&2 && fail "推送网关没有装上（见上面）"; }
# The app that install.sh sets the gateway up for: app_id in contracts/constants.yaml.
app=$(sed -n 's/^DEFAULT_PUSH_APP_ID=//p' "$install")
[ -n "$app" ] || fail "$install 里没有 DEFAULT_PUSH_APP_ID"
apps=$app.unifiedpush、$app.android、$app.ios、$app.ios.sandbox
grep -qx "通过  推送网关只收这几个 App 的推送：$apps" "$work/on.log" ||
  fail "自检里没有看到推送网关认得四个平台的 App"
key=$(sed -n 's/^    VAPID 公钥 *//p' "$work/on.log")
# LC_ALL=C: in Turkish, which the CI job installs in, [a-z] has no "i".
LC_ALL=C grep -Eqx '[A-Za-z0-9_-]{87}' <<<"$key" || fail "安装脚本没有打印 VAPID 公钥"
pass "在装好的服务器上打开了推送网关，它认得四个平台的 App，自检全部通过"

# trusted SERVICE: the root certificates that a program there trusts, one a line.
trusted() {
  compose exec -T "$1" python -c 'import ssl
for root in ssl.create_default_context().get_ca_certs(True):
    print(ssl.DER_cert_to_PEM_cert(root).replace("\n", ""))' | sort
}
trusted synapse >"$work/roots" && trusted push >"$work/push-roots" || fail "看不到容器里的根证书"
[ "$(wc -l <"$work/roots")" -gt 50 ] || fail "Synapse 的容器里只有 $(wc -l <"$work/roots") 个根证书"
cmp -s "$work/roots" "$work/push-roots" || fail "推送网关信任的根证书和 Synapse 的不一样"
pass "推送网关信任的根证书就是 Synapse 的那 $(wc -l <"$work/roots") 个"

# ---- 2. pushes ----------------------------------------------------------------------
docker run --rm --network usir_push --network-alias "$service" --add-host "$push:host-gateway" \
  --entrypoint python -e PUSH_DOMAIN="$push" -e PUSH_VAPID_KEY="$key" -e PUSH_SERVICE="$service" \
  -e PUSH_APP_ID="$app.unifiedpush" \
  -e PUSH_CA="$(cat "$home/data/caddy/caddy/pki/authorities/local/root.crt")" \
  "$(setting USIR_SYNAPSE_IMAGE)" -I -c "$(cat "$root/tests/e2e/wp1/push_gateway.py")" \
  >"$work/names" || fail "推送的这一段没有通过（见上面）"
[ "$(wc -l <"$work/names")" -gt 50 ] || fail "没有拿到用过的编号和推送标识"

# ---- 3. logs ------------------------------------------------------------------------
compose logs --no-color push ingress >"$work/logs"
for line in "push service $service:8080 answered 503" "unknown app ID org.example.other"; do
  grep -qF "$line" "$work/logs" || fail "推送网关的日志里没有“$line”"
done
found=$(grep -cF -f "$work/names" "$work/logs" || true)
[ "$found" = 0 ] || fail "推送网关或入口代理的日志里有 $found 行带着用过的编号、推送标识或者地址"
pass "日志里看得到推送服务出错，没有消息和房间的编号、手机的推送标识和地址（查了 $(wc -l <"$work/names") 个）"

# ---- 4. off -------------------------------------------------------------------------
bash "$install" --home "$home" --no-backup --push-domain "" >"$work/off.log" 2>&1 ||
  { tail -n 40 "$work/off.log" >&2 && fail "推送网关没有去掉（见上面）"; }
[ -z "$(docker ps -aq --filter label=com.docker.compose.project=usir \
  --filter label=com.docker.compose.service=push)" ] || fail "推送网关的容器还在"
if docker network inspect usir_push >/dev/null 2>&1; then fail "推送网关的网络还在"; fi
if (exec 3<>/dev/tcp/127.0.0.1/5000) 2>/dev/null; then fail "5000 端口还连得上"; fi
if curl -sk -o /dev/null --max-time 10 --noproxy '*' --resolve "$push:443:127.0.0.1" "https://$push/"; then
  fail "推送网关的域名还有应答"
fi
[ "$(ls "$home/secrets/push")" = vapid_private_key.pem ] ||
  fail "去掉以后只应该留下 VAPID 的密钥：$(ls "$home/secrets/push" | tr '\n' ' ')"
pass "去掉以后容器、网络、端口和网站都没有了，苹果的密钥删掉了，自检全部通过"
echo "全部通过。"
