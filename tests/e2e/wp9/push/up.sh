#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Starts what push notifications need beside the development environment (compose.yaml):
#
#   tests/e2e/wp9/push/up.sh
#
# The gateway has the configuration that server/deploy/install.sh writes for the official
# server, but for a VAPID key of its own, which ntfy does not ask about: nobody has the one
# to the placeholder in contracts/constants.yaml. hs1 starts anew, to trust its certificate.
#
# Needs the environment (tools/dev/env.sh up).

set -euo pipefail

root="$(cd "$(dirname "$0")/../../../.." && pwd)"
dev="$root/server/deploy/dev"
home="$dev/.local/push"
app="$(sed -n 's/^DEFAULT_PUSH_APP_ID=//p' "$root/server/deploy/install.sh")"

install -d "$home/certs"
install -m 0644 "$("$root/tools/dev/env.sh" ca)" "$home/certs/ca-certificates.crt"
install -m 0644 "$root"/server/deploy/push/usir_push_{log,urgency}.py "$home"
[ -s "$home/vapid_private_key.pem" ] ||
  openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$home/vapid_private_key.pem" 2>/dev/null
{
  cat "$root/server/deploy/push/sygnal.yaml"
  cat <<YAML

apps:
  "$app.unifiedpush":
    type: usir_push_urgency.HighUrgencyWebpushPushkin
    vapid_private_key: /config/vapid_private_key.pem
    vapid_contact_email: postmaster@usir.test
    allowed_endpoints: ["ntfy.sh"]
    ttl: 259200
YAML
} >"$home/push.yaml"
docker compose -f "$dev/compose.yaml" -f "$root/tests/e2e/wp9/push/compose.yaml" \
  up -d --no-deps --wait hs1 push-ingress gateway ntfy
