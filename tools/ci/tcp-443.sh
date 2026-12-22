#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
#
# Is TCP 443 free on this runner? Writes taken=true or taken=false to
# $GITHUB_OUTPUT; the job's later steps run only when it is free.
#
# server/deploy/install.sh wants the port to itself. On a few of GitHub's
# runners, 5 of the first 210 that installed a server, a program of the platform,
# outbound-proxy, holds it from the start (#120). It is not ours to stop: the
# runner's own connections may go through it. So the job installs nothing there.
# For a pull request another job does its work on another runner (server.yml).
# That one sets LAST_RUNNER=true: there is no third, so the script fails when the
# port is taken. The nightly job leaves it for the next night.
set -euo pipefail

holder=$(sudo ss -Hltnp 'sport = :443' | awk '{print $NF}' | sort -u | tr '\n' ' ')
if [ -z "$holder" ]; then
  echo "taken=false" >>"$GITHUB_OUTPUT"
elif [ "${LAST_RUNNER:-false}" = true ]; then
  echo "::error::TCP 443 is taken on the second runner too, by $holder(#120): re-run the failed jobs"
  exit 1
else
  echo "taken=true" >>"$GITHUB_OUTPUT"
  echo "::notice::TCP 443 is taken on this runner, by $holder(#120): no server is installed here"
fi
