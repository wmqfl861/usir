# SPDX-License-Identifier: AGPL-3.0-only
"""Single functions of the scripts in server/deploy/, run with bash and test values."""

from __future__ import annotations

import os
import re
import shutil
import subprocess
from pathlib import Path

DEPLOY = Path(__file__).resolve().parents[3] / "deploy"
BASH = shutil.which("bash")
#: What load_official_settings of install.sh leaves when none of its options is given.
NO_OFFICIAL_SETTINGS = {
    "GOOGLE_CLIENT_IDS": "",
    "APPLE_CLIENT_IDS": "",
    "SMS_URL": "",
    "SMS_SIGNATURE": "",
    "DIRECTORY_URL": "",
    "DIRECTORY_ADMIN": "no",
}


def functions(script: str, *names: str) -> str:
    text = (DEPLOY / script).read_text(encoding="utf-8")
    found = []
    for name in names:
        function = re.search(rf"^{name}\(\) \{{$.*?^\}}$", text, re.M | re.S) or re.search(
            rf"^{name}\(\) \{{ .*\}}$", text, re.M
        )
        assert function is not None, name
        found.append(function.group(0))
    return "\n".join(found)


def constants(script: str, *names: str) -> str:
    text = (DEPLOY / script).read_text(encoding="utf-8")
    found = []
    for name in names:
        line = re.search(rf"^{name}=.*$", text, re.M)
        assert line is not None, name
        found.append(line.group(0))
    return "\n".join(found)


# The constants of each script that its functions use.
CONSTANTS = {
    "backup.sh": (
        "FORMAT",
        "MARGIN_KB",
        "LOCK_WAIT",
        "KNOWN_OWNERS",
        "KNOWN_GROUPS",
        "RESTORE_MARK",
    ),
    "install.sh": ("RESTORE_MARK", "RESTORED_SETTINGS", "SYNAPSE_UID"),
}


def own_umask(script: str) -> str:
    """The umask line a script sets before anything else."""
    text = (DEPLOY / script).read_text(encoding="utf-8")
    line = re.search(r"^umask [0-7]{3}$", text, re.M)
    assert line is not None, script
    return line.group(0)


def bash(
    script: str,
    names: tuple[str, ...],
    body: str,
    *,
    stdin: str | None = None,
    env: dict[str, str] | None = None,
    cwd: Path | None = None,
    bin_dir: Path | None = None,
) -> subprocess.CompletedProcess[str]:
    """``body`` after the functions ``names`` of ``script``, with chown left out.

    The functions run with the script's own umask. ``bin_dir`` comes first in PATH: the
    stand-ins for age and age-keygen.
    """
    assert BASH is not None
    known = CONSTANTS.get(script, ())
    program = "\n".join(
        [
            "set -euo pipefail",
            own_umask(script),
            "chown() { :; }",
            'say() { printf "==> %s\\n" "$*"; }',
            'warn() { printf "注意：%s\\n" "$*" >&2; }',
            'die() { printf "错误：%s\\n" "$1" >&2; exit "${2:-1}"; }',
            constants(script, *known),
            functions(script, *names),
            body,
        ]
    )
    path = os.environ.get("PATH", "")
    if bin_dir is not None:
        path = f"{bin_dir}{os.pathsep}{path}"
    return subprocess.run(  # noqa: S603 - a fixed script with test values
        [BASH, "-c", program],
        input=stdin,
        capture_output=True,
        text=True,
        env={"PATH": path, **(env or {})},
        cwd=cwd,
        check=False,
    )
