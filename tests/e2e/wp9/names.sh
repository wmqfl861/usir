# SPDX-License-Identifier: AGPL-3.0-only
# shellcheck shell=bash
#
# The names of the app that contracts/constants.yaml decides, out of the file that the build for
# iOS takes them from. To be sourced.
# shellcheck disable=SC2034

name_of() { sed -n "s/^$1 = //p" "$(dirname "${BASH_SOURCE[0]}")/../../../app/ios/Flutter/Constants.xcconfig"; }
app_id="$(name_of APP_ID)"
website_domain="$(name_of WEBSITE_DOMAIN)"
: "${app_id:?}" "${website_domain:?}"
