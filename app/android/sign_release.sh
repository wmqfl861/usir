#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Signs the packages of a release of the app (docs/adr/0035): an .apk, which
# phones take as it is, with the key of the app, and an .aab with the one by
# which Google Play knows who uploads it.
#
#   app/android/sign_release.sh [--trial] <directory> <package>...
#
# The signed packages go into the directory. Each key is a key store in PKCS #12
# with the one key "usir", in the environment and in base64, and with it the
# password:
#
#   ANDROID_APP_KEY      ANDROID_APP_KEY_PASSWORD
#   ANDROID_UPLOAD_KEY   ANDROID_UPLOAD_KEY_PASSWORD, only for an .aab
#
# With --trial it makes them up, and nothing that it signs is of any use.
#
# Needs a JDK and the build tools of the Android SDK. Whatever else runs where
# this does may see the keys, so in the pipeline nothing else does.

set -euo pipefail
umask 077

trial=no
if [ "${1:-}" = --trial ]; then
  trial=yes
  shift
fi
if [ $# -lt 2 ]; then
  echo "usage: $0 [--trial] <directory> <package>..." >&2
  exit 2
fi
mkdir -p "$1"
signed="$(cd "$1" && pwd)"
shift
tools="$(find "$ANDROID_HOME/build-tools" -mindepth 1 -maxdepth 1 ! -name '*-*' | sort -V | tail -n 1)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

fail() {
  echo "error: $1" >&2
  exit 1
}

keys=(ANDROID_APP_KEY)
for package in "$@"; do
  if [[ "$package" = *.aab ]]; then
    keys+=(ANDROID_UPLOAD_KEY)
    break
  fi
done
if [ "$trial" = yes ]; then
  for key in "${keys[@]}"; do
    password="$(head -c 24 /dev/urandom | base64)"
    export "${key}_PASSWORD=$password"
    keytool -genkeypair -keystore "$work/$key" -storetype PKCS12 -storepass:env "${key}_PASSWORD" -alias usir \
      -keyalg RSA -keysize 4096 -sigalg SHA256withRSA -validity 36500 -dname 'CN=Trial' 2>/dev/null
  done
else
  for key in "${keys[@]}"; do
    [ -n "${!key:-}" ] || fail "there is no $key: see app/release/README.md"
    base64 -d <<<"${!key}" >"$work/$key" || fail "$key is not base64"
  done
fi

# certificate <keytool's way to name what has it>...: its SHA-256, as AA:BB:...
certificate() {
  local printed
  printed="$(keytool "$@")" || fail "keytool $*: ${printed%%$'\n'*}"
  sed -n 's/^.*SHA256: \([0-9A-F:]*\)$/\1/p' <<<"$printed" | sort -u
}
app="$(certificate -list -v -keystore "$work/ANDROID_APP_KEY" -storepass:env ANDROID_APP_KEY_PASSWORD -alias usir)"
echo "the app's certificate: $app"
if [ -f "$work/ANDROID_UPLOAD_KEY" ]; then
  upload="$(certificate -list -v -keystore "$work/ANDROID_UPLOAD_KEY" -storepass:env ANDROID_UPLOAD_KEY_PASSWORD -alias usir)"
  [ "$app" != "$upload" ] || fail 'the key for uploads is that of the app: whoever gets hold of it could sign updates'
  echo "the one for uploads: $upload"
fi

for package in "$@"; do
  name="$(basename "$package")"
  # It goes into the line at the end, which has to say one thing only.
  [[ "$name" =~ ^[A-Za-z0-9._-]+$ ]] || fail "$(printf 'a package has a strange name: %q' "$name")"
  out="$signed/$name"
  case "$name" in
    *.apk)
      # The debug key's signature goes. What is not compressed has to stay
      # where a phone can use it out of the package, also one with pages of
      # 16 KB.
      "$tools/apksigner" sign --ks "$work/ANDROID_APP_KEY" --ks-pass env:ANDROID_APP_KEY_PASSWORD --ks-key-alias usir \
        --v4-signing-enabled false --out "$out" "$package"
      "$tools/zipalign" -c -P 16 4 "$out" || fail "$name is not aligned"
      found="$("$tools/apksigner" verify --print-certs "$out" | sed -n 's/^.*certificate SHA-256 digest: //p' | sort -u)"
      [ "$found" = "$(tr -d : <<<"$app" | tr '[:upper:]' '[:lower:]')" ] || fail "$name has another certificate: $found"
      ;;
    *.aab)
      # To the debug key's signature jarsigner would only add another.
      cp "$package" "$out"
      if unzip -Z1 "$out" META-INF/MANIFEST.MF >/dev/null 2>&1; then
        zip -q -d "$out" META-INF/MANIFEST.MF 'META-INF/*.SF' 'META-INF/*.RSA' 'META-INF/*.DSA' 'META-INF/*.EC'
      fi
      jarsigner -keystore "$work/ANDROID_UPLOAD_KEY" -storepass:env ANDROID_UPLOAD_KEY_PASSWORD \
        -sigalg SHA256withRSA -digestalg SHA-256 "$out" usir >/dev/null
      verified="$(jarsigner -verify "$out")"
      grep -qx 'jar verified.' <<<"$verified" || fail "$name is not signed"
      found="$(certificate -printcert -jarfile "$out")"
      [ "$found" = "$upload" ] || fail "$name has another certificate: $found"
      ;;
    *) fail "$name is neither an .apk nor an .aab" ;;
  esac
  # app/release/app_release.py reads this in the log.
  echo "signed $name $(sha256sum "$out" | cut -d ' ' -f 1) $(stat -c %s "$out") bytes"
done
