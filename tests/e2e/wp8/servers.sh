# SPDX-License-Identifier: AGPL-3.0-only
# shellcheck shell=bash
#
# Lets the core library of this checkout find and trust the two servers of the development
# environment. Adds them to /etc/hosts if they are not there. To be sourced.

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)"
names=hs1.usir.test,hs2.usir.test

# The ingress proxies in the development network, where they listen on the
# port that the app asks.
for entry in "10.231.0.10 hs1.usir.test" "10.231.0.20 hs2.usir.test"; do
  if ! getent hosts "${entry#* }" >/dev/null; then
    as_root=()
    [ "$(id -u)" = 0 ] || as_root=(sudo)
    echo "$entry" | "${as_root[@]}" tee -a /etc/hosts >/dev/null
  fi
done

# The core library asks the system which authorities to trust.
SSL_CERT_FILE="$("$root/tools/dev/env.sh" ca)"
export SSL_CERT_FILE
export USIR_FFI_LIBRARY="${USIR_FFI_LIBRARY:-$root/core/target/debug/libusir_ffi.so}"
# Behind a proxy: not for these servers.
export no_proxy="${no_proxy:+$no_proxy,}$names" NO_PROXY="${NO_PROXY:+$NO_PROXY,}$names"
