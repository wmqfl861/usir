# SPDX-License-Identifier: AGPL-3.0-only
"""The scripts of server/deploy/ on machines that are set to another language.

What a language changes in a shell: which letters are in ``[a-z]``, what ``${x,,}`` makes of
them, how a decimal is written, the order of ``sort``. Turkish has the most of it: "i" is not
in ``[a-z]``, and the small letter of "I" is "ı". So a signed version was refused there, and
most server names. In CI the whole installation runs like that (server.yml, install).
"""

from __future__ import annotations

import json
import shutil
import subprocess
from pathlib import Path

import pytest

from tests.deploy.scripts import DEPLOY, bash
from tests.deploy.test_release_verify import VECTORS, accepts

LANGUAGE = "export LC_ALL=C.UTF-8"
SCRIPTS = sorted(path.name for path in DEPLOY.glob("*.sh"))


@pytest.fixture(scope="module")
def turkish(tmp_path_factory: pytest.TempPathFactory) -> dict[str, str]:
    """The environment of a machine that is set to Turkish."""
    there = tmp_path_factory.mktemp("languages")
    localedef = shutil.which("localedef")
    if localedef is None or not Path("/usr/share/i18n/locales/tr_TR").exists():
        pytest.skip("needs the sources of the languages (apt-get install locales)")
    made = [localedef, "-i", "tr_TR", "-f", "UTF-8", str(there / "tr_TR.UTF-8")]
    subprocess.run(made, check=True)  # noqa: S603 - a fixed command
    return {"LOCPATH": str(there), "LC_ALL": "tr_TR.UTF-8", "LANG": "tr_TR.UTF-8"}


@pytest.mark.parametrize("script", SCRIPTS)
def test_a_script_sets_its_language_before_it_does_anything(script: str) -> None:
    text = (DEPLOY / script).read_text(encoding="utf-8")
    code = [line for line in text.splitlines() if line and not line.startswith("#")]
    before = code[: code.index(LANGUAGE)]
    assert all(line.startswith(("set ", "umask ")) for line in before), before
    # And nothing sets another one, but for a single command.
    assert "LANG=" not in text
    assert text.count("export LC_") == 1


def test_a_signed_version_is_one_in_turkish_too(turkish: dict[str, str]) -> None:
    for case in VECTORS["read"]:
        is_good = "manifest" in case
        assert accepts(case["text"], case["trusted"], env=turkish) == is_good, case["id"]
        # Else it would be one in any language.
        assert not is_good or set("iI") & set(json.loads(case["text"])["sig"]), case["id"]


def test_a_server_may_have_an_i_in_its_name(turkish: dict[str, str]) -> None:
    done = bash(
        "install.sh",
        ("domain_name",),
        # The machine is as Turkish as it says: without the script's own language.
        '(LC_ALL=tr_TR.UTF-8; [[ i =~ ^[a-z]$ ]] && exit 1; name=I; [ "${name,,}" != i ]) &&\n'
        'DOMAIN=Biri.EXAMPLE.org\nDOMAIN=${DOMAIN,,}\ndomain_name "$DOMAIN" && echo "$DOMAIN"',
        env=turkish,
    )
    assert (done.stdout, done.stderr) == ("biri.example.org\n", "")
