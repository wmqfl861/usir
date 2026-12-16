#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Prints the environment for cross-compiling the core library to Android with
# the NDK, as KEY=VALUE lines: the C compiler, archiver and linker for the
# target, used by Cargo, the cc crate, aws-lc-sys and openssl-src.
#
#   tools/ci/android-env.sh <rust-target> [api-level] >> "$GITHUB_ENV"     (CI)
#   set -a; eval "$(tools/ci/android-env.sh aarch64-linux-android)"; set +a (locally)
#
# The NDK comes from ANDROID_NDK_ROOT, ANDROID_NDK_HOME or
# ANDROID_NDK_LATEST_HOME (set on GitHub's Ubuntu runners). The API level is
# the app's minimum Android version, 24 (Android 7.0) by default.
set -euo pipefail

target=${1:?usage: android-env.sh <rust-target> [api-level]}
api=${2:-24}
ndk=${ANDROID_NDK_ROOT:-${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:-}}}
if [ -z "$ndk" ] || [ ! -d "$ndk" ]; then
  echo "android-env.sh: no Android NDK; set ANDROID_NDK_ROOT" >&2
  exit 1
fi

case "$(uname -s)" in
  Linux) host=linux-x86_64 ;;
  Darwin) host=darwin-x86_64 ;;
  *) echo "android-env.sh: unsupported host $(uname -s)" >&2; exit 1 ;;
esac

case "$target" in
  aarch64-linux-android) clang=aarch64-linux-android ;;
  x86_64-linux-android) clang=x86_64-linux-android ;;
  armv7-linux-androideabi) clang=armv7a-linux-androideabi ;;
  i686-linux-android) clang=i686-linux-android ;;
  *) echo "android-env.sh: not an Android target: $target" >&2; exit 1 ;;
esac

bin="$ndk/toolchains/llvm/prebuilt/$host/bin"
if [ ! -x "$bin/${clang}${api}-clang" ]; then
  echo "android-env.sh: $bin/${clang}${api}-clang not found" >&2
  exit 1
fi

lower=${target//-/_}
upper=$(printf '%s' "$lower" | tr '[:lower:]' '[:upper:]')
echo "ANDROID_NDK_ROOT=$ndk"
echo "CC_$lower=$bin/${clang}${api}-clang"
echo "CXX_$lower=$bin/${clang}${api}-clang++"
echo "AR_$lower=$bin/llvm-ar"
echo "RANLIB_$lower=$bin/llvm-ranlib"
echo "CARGO_TARGET_${upper}_LINKER=$bin/${clang}${api}-clang"
