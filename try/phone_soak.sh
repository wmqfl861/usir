#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# An experiment, not to be merged (try/phone_soak.py).
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=tests/e2e/wp8/servers.sh
. "$root/tests/e2e/wp8/servers.sh"
work="$(mktemp -d)"
trap 'sudo rm -rf "$work"' EXIT
export PROFILES="$work/profiles"
mkdir "$PROFILES"
dart compile exe --packages="$root/app/.dart_tool/package_config.json" \
  -o "$work/real" "$root/app/test/three_phones/phone.dart"
# Every phone says who it is by where it keeps its data: …/<world>/<name>.
cat > "$work/phone" <<'PHONE'
#!/usr/bin/env bash
at="$(basename "$(dirname "$1")")-$(basename "$1")"
export LD_PRELOAD=/usr/lib/x86_64-linux-gnu/libjemalloc.so.2
export MALLOC_CONF="prof:true,lg_prof_sample:17,narenas:2,prof_prefix:$PROFILES/$at"
exec "$(dirname "$0")/real" "$@"
PHONE
chmod +x "$work/phone"
python3 -u "$root/try/phone_soak.py" --phone "$work/phone" --library "$USIR_FFI_LIBRARY" "$@"
