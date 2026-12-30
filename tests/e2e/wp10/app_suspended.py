# SPDX-License-Identifier: AGPL-3.0-only
"""Somebody whose message is deleted, whose community is closed or leaves the directory and
whose account is suspended finds out why in the app, and whoever reported a community what
came of it (AC12, R10-06, R10-08, R10-09, R10-16, R10-17).

    python3 tests/e2e/wp10/app_suspended.py

tests/e2e/wp7/app.sh runs it at its end: it needs the development environment, Flutter, the
core library for this machine and what that script sets up for the way to hs1. Runs
app/integration_test/suspended_test.dart with sessions of the operators of hs1 and of hs2,
which is the official server for the directory, from one-time login links, which are not
printed. message_deletion.py, closure.py, directory_admin.py, accounts.py and reports.py go
through what the servers refuse and tell; here the app and its core library ask, and show the
words of the operator.
"""

# Runs the flutter command that the shell finds, with fixed arguments.
# ruff: noqa: S603, S607

import os
import subprocess
import sys

from devenv import HS1, HS2, ROOT, admin_session

TEST = "integration_test/suspended_test.dart"

run = subprocess.run(
    ["flutter", "test", "--no-pub", TEST, "-d", "flutter-tester", "--reporter", "expanded"],
    cwd=ROOT / "app",
    env={
        **os.environ,
        "USIR_DEV_OPERATOR": admin_session("hs1", HS1),
        "USIR_DEV_DIRECTORY_OPERATOR": admin_session("hs2", HS2),
    },
    check=False,
)
sys.exit(run.returncode)
