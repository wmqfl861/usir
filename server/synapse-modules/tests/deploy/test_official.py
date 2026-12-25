# SPDX-License-Identifier: AGPL-3.0-only
"""The options of install.sh for the official server: Google, Apple, SMS, the directory.

What install.sh writes for them, by its own functions, is read here by the module's own
parsers, so that an option of the script that the module does not take fails a test and
not the start of a server.
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import Any

import pytest
import yaml

from tests.deploy.scripts import bash, configure, functions
from usir_synapse import UsirModule
from usir_synapse.auth.admin import config_body
from usir_synapse.auth.oidc import parse_provider
from usir_synapse.auth.sms import MAX_SIGNATURE, SmsConfig, parse_sms_config
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi
from usir_synapse.directory import parse_settings
from usir_synapse.governance import OPTIONS as GOVERNANCE_OPTIONS
from usir_synapse.governance.assertions import AssertionKey

GOOGLE = "1-web.apps.googleusercontent.com,1-ios.apps.googleusercontent.com"
APPLE = "org.example.app,org.example.app.web"
SMS = "https://sms.example.org/v1/send"
DIRECTORY = "https://directory.example.org"
ROOT = Path(__file__).parents[4]


def module(home: Path) -> Any:
    config = yaml.safe_load((home / "config" / "server.yaml").read_text(encoding="utf-8"))
    (entry,) = config["modules"]
    return entry["config"]


def test_a_server_without_them_has_none_of_it(tmp_path: Path) -> None:
    done = configure(tmp_path, "--directory-url", "")  # the only one that may have a default
    assert done.returncode == 0, done.stderr
    config = module(tmp_path)
    assert set(config["auth"]) == {"identity_key_path", "admin_link_key_path", "updates"}
    assert "directory" not in config
    assert set(config["governance"]) == {"admin_ui_dir", "evidence_key_path", "watch_host"}
    assert not (tmp_path / "secrets/synapse/directory_assertion_key").exists()


def test_the_module_takes_what_the_options_write(tmp_path: Path) -> None:
    token = tmp_path / "token"
    token.write_text("not-a-real-token\n", encoding="utf-8")
    home = tmp_path / "home"
    options = (
        *("--google-client-ids", GOOGLE, "--apple-client-ids", APPLE),
        *("--sms-url", SMS, "--sms-token-file", str(token), "--sms-signature", "示例公司"),
        *("--directory-url", f"{DIRECTORY}/", "--directory-admin", "yes"),
    )
    done = configure(home, *options)
    assert done.returncode == 0, done.stderr
    config = module(home)
    assert parse_provider("google", config["auth"]["google"]).client_ids == tuple(GOOGLE.split(","))
    assert parse_provider("apple", config["auth"]["apple"]).client_ids == tuple(APPLE.split(","))
    assert parse_settings(config["directory"]).url == DIRECTORY
    # The secrets are files of their own, not in what everyone on the machine can read.
    secrets = home / "secrets/synapse"
    assert config["auth"]["sms"].pop("token_path") == "/run/usir/sms_token"
    assert parse_sms_config(config["auth"]["sms"]) == SmsConfig("webhook", SMS, None, "示例公司")
    assert (secrets / "sms_token").read_text(encoding="utf-8") == "not-a-real-token\n"
    assert (secrets / "sms_token").stat().st_mode & 0o777 == 0o400
    governance = config["governance"]
    assert set(governance) <= GOVERNANCE_OPTIONS
    assert governance["directory_assertion_key_path"] == "/run/usir/directory_assertion_key"
    key = (secrets / "directory_assertion_key").read_text(encoding="ascii")
    AssertionKey.parse(key)
    readable = (home / ".env").read_text(encoding="utf-8") + str(config)
    assert "not-a-real-token" not in readable and key.strip() not in readable

    # The next run keeps all of it, with nothing given again.
    assert configure(home).returncode == 0
    assert module(home)["auth"]["sms"].pop("token_path") == "/run/usir/sms_token"
    again = module(home)
    again["auth"]["sms"].pop("token_path")
    assert again == config
    assert (secrets / "directory_assertion_key").read_text(encoding="ascii") == key

    # And empty values take it away again: the token too, the assertion key stays.
    off = ("--google-client-ids", "", "--apple-client-ids", "", "--sms-url", "")
    assert configure(home, *off, "--directory-url", "").returncode == 0
    without = module(home)
    assert set(without["auth"]) == {"identity_key_path", "admin_link_key_path", "updates"}
    assert "directory" not in without
    assert "directory_assertion_key_path" not in without["governance"]
    assert not (secrets / "sms_token").exists()
    assert (secrets / "directory_assertion_key").exists()


def version_with(tmp_path: Path, **values: str) -> Path:
    """The source of a version in which these values are the real ones."""
    names = ("OFFICIAL_SERVER_NAME", "APP_ID", "GOOGLE_WEB_CLIENT_ID", "APPLE_SERVICES_ID")
    lines = [
        f"/** What it is.{'' if name in values else ' A placeholder.'} */\n"
        f'export const {name} = "{values.get(name, "usir.example")}";'
        for name in names
    ]
    constants = tmp_path / "source/web/shared/constants.ts"
    constants.parent.mkdir(parents=True, exist_ok=True)
    constants.write_text("\n\n".join(lines) + "\n", encoding="utf-8")
    return tmp_path / "source"


def app_with(tmp_path: Path, google: str, apple: str) -> Path:
    values = {"APP_ID": "org.usir.app", "GOOGLE_WEB_CLIENT_ID": google, "APPLE_SERVICES_ID": apple}
    return version_with(tmp_path, **values)


def test_a_server_can_take_the_logins_of_the_app_as_it_is(tmp_path: Path) -> None:
    """Nobody has to register anything with Google and Apple for that."""

    def ids() -> list[list[str]]:
        auth = module(tmp_path)["auth"]
        return [auth[name]["client_ids"] for name in ("google", "apple")]

    options = ("--google-client-ids", "app", "--apple-client-ids", "app")
    source = app_with(tmp_path, "1-web.apps.googleusercontent.com", "org.usir.login")
    done = configure(tmp_path, *options, source=source)
    assert done.returncode == 0, done.stderr
    assert ids() == [["1-web.apps.googleusercontent.com"], ["org.usir.app", "org.usir.login"]]
    # An upgrade follows the app.
    source = app_with(tmp_path, "2-web.apps.googleusercontent.com", "org.usir.login2")
    assert configure(tmp_path, source=source).returncode == 0
    assert ids() == [["2-web.apps.googleusercontent.com"], ["org.usir.app", "org.usir.login2"]]


@pytest.mark.parametrize("option", ["--google-client-ids", "--apple-client-ids"])
def test_not_before_the_app_has_real_ids(tmp_path: Path, option: str) -> None:
    done = configure(tmp_path, option, "app", source=version_with(tmp_path))
    assert done.returncode == 2 and f"{option} app" in done.stderr
    assert not (tmp_path / "config/server.yaml").exists()


def test_a_server_that_was_told_nothing_uses_the_projects_directory(tmp_path: Path) -> None:
    def directory(*options: str, project: str = "example.org") -> str | None:
        source = version_with(tmp_path, **({"OFFICIAL_SERVER_NAME": project} if project else {}))
        done = configure(tmp_path, *options, source=source)
        assert done.returncode == 0, done.stderr
        settings = module(tmp_path)
        assert "directory_assertion_key_path" not in settings["governance"]
        return parse_settings(settings.get("directory", {})).url

    assert directory(project="") is None  # there is none before the project has a name
    # From the version on that has it. It follows that version, being written down nowhere.
    assert directory() == "https://directory.example.org"
    assert directory(project="example.net") == "https://directory.example.net"
    # An operator who does not want it is not given it back by the next upgrade.
    assert directory("--directory-url", "") is None
    assert directory() is None
    # Another one stays as well, whatever becomes of the project's.
    assert directory("--directory-url", "https://elsewhere.example.org/") == (
        "https://elsewhere.example.org"
    )
    assert directory(project="example.net") == "https://elsewhere.example.org"


def test_to_manage_a_directory_from_here_takes_its_address(tmp_path: Path) -> None:
    """The project's takes no orders from a server that merely uses it."""
    source = version_with(tmp_path, OFFICIAL_SERVER_NAME="example.org")
    for more in ((), ("--directory-url", "")):
        done = configure(tmp_path, "--directory-admin", "yes", *more, source=source)
        assert done.returncode == 2 and "--directory-url" in done.stderr
    options = ("--directory-admin", "yes", "--directory-url", DIRECTORY)
    assert configure(tmp_path, *options, source=source).returncode == 0
    assert "directory_assertion_key_path" in module(tmp_path)["governance"]
    # What was managed goes with its address.
    assert configure(tmp_path, "--directory-url", "", source=source).returncode == 0
    assert "directory_assertion_key_path" not in module(tmp_path)["governance"]


def test_the_script_knows_which_values_are_decided() -> None:
    constants = yaml.safe_load((ROOT / "contracts/constants.yaml").read_text(encoding="utf-8"))
    decided = {entry["name"] for entry in constants["constants"] if not entry.get("placeholder")}
    names = [entry["name"].upper() for entry in constants["constants"]]
    script = f"root={ROOT}\nfor n in {' '.join(names)}; do ! decided $n || echo $n; done"
    done = bash("install.sh", ("decided",), script)
    assert set(done.stdout.split()) == {name.upper() for name in decided}


def test_another_sms_gateway_never_gets_the_token_of_the_last(tmp_path: Path) -> None:
    token = tmp_path / "token"
    token.write_text("not-a-real-token\n", encoding="utf-8")
    home = tmp_path / "home"
    assert configure(home, "--sms-url", SMS, "--sms-token-file", str(token)).returncode == 0
    assert configure(home, "--sms-signature", "示例公司", "--sms-url", SMS).returncode == 0
    assert (home / "secrets/synapse/sms_token").exists()
    assert configure(home, "--sms-url", "http://127.0.0.1:9000/send").returncode == 0
    assert not (home / "secrets/synapse/sms_token").exists()
    sms = module(home)["auth"]["sms"]
    assert parse_sms_config(sms) == SmsConfig(
        "webhook", "http://127.0.0.1:9000/send", None, "示例公司"
    )


@pytest.mark.parametrize(
    ("options", "says"),
    [
        (("--google-client-ids", "a,,b"), "--google-client-ids"),
        (("--google-client-ids", "a,b,a"), "--google-client-ids"),
        (("--google-client-ids", 'a","b'), "--google-client-ids"),
        (("--apple-client-ids", "org.example app"), "--apple-client-ids"),
        (("--apple-client-ids", ",".join(f"id{n}" for n in range(21))), "--apple-client-ids"),
        (("--sms-url", "http://sms.example.org/send"), "--sms-url"),
        (("--sms-url", "http://127.0.0.1.example.org/send"), "--sms-url"),
        (("--sms-url", f"{SMS}?token=x"), "--sms-url"),
        (("--sms-url", "https://user:x@sms.example.org/send"), "--sms-url"),
        (("--sms-url", "https://sms.example.org:99999/send"), "--sms-url"),
        (("--sms-url", SMS, "--sms-signature", "字"), "--sms-signature"),
        (("--sms-url", SMS, "--sms-signature", "字" * (MAX_SIGNATURE + 1)), "--sms-signature"),
        (("--sms-url", SMS, "--sms-signature", "【示例】"), "--sms-signature"),
        (("--sms-url", SMS, "--sms-signature", "示 例"), "--sms-signature"),
        (("--sms-url", SMS, "--sms-signature", '示例"'), "--sms-signature"),
        (("--sms-url", SMS, "--sms-token-file", "/nowhere"), "--sms-token-file"),
        (("--sms-token-file", "/nowhere"), "--sms-url"),
        (("--sms-signature", "示例公司"), "--sms-url"),
        (("--directory-url", "http://directory.example.org"), "--directory-url"),
        (("--directory-url", "directory.example.org"), "--directory-url"),
        (("--directory-admin", "yes"), "--directory-url"),
        (("--directory-url", DIRECTORY, "--directory-admin", "on"), "--directory-admin"),
    ],
)
def test_wrong_values_stop_before_anything_is_written(
    tmp_path: Path, options: tuple[str, ...], says: str
) -> None:
    done = configure(tmp_path, *options)
    assert done.returncode == 2
    assert says in done.stderr
    assert not list((tmp_path / "config").iterdir())
    assert not list((tmp_path / "secrets/synapse").iterdir())


def test_the_longest_signature_counts_characters_in_any_locale(tmp_path: Path) -> None:
    done = configure(tmp_path, "--sms-url", SMS, "--sms-signature", "字" * MAX_SIGNATURE)
    assert done.returncode == 0, done.stderr
    assert parse_sms_config(module(tmp_path)["auth"]["sms"]).signature == "字" * MAX_SIGNATURE


def test_the_directorys_section_names_this_server() -> None:
    """What the closing notes give for the directory's configuration (config/example.toml
    of server/directory), with the key line of the module's own command."""
    line = AssertionKey(bytes(32)).directory_line()
    done = bash(
        "install.sh",
        ("directory_admin_section",),
        f"directory_admin_section '{line}'",
        env={"DOMAIN": "example.org", "DIRECTORY_URL": "https://Directory.example.org:8443/d"},
    )
    import tomllib

    assert tomllib.loads(done.stdout) == {
        "admin": {
            "issuer": "example.org",
            "audience": "directory.example.org",
            "origins": ["https://example.org"],
            "keys": tomllib.loads(line),
        }
    }
    command = functions("install.sh", "admin_key_line")
    assert "usir_synapse.governance.assertions /run/usir/directory_assertion_key" in command


# -- docs/launch.md, which is followed once and by hand ----------------------------------

RUNBOOK = (ROOT / "docs/launch.md").read_text(encoding="utf-8")


def test_the_runbook_names_options_and_constants_that_there_are() -> None:
    taken: set[str] = set()
    for script in ("install.sh", "publish-site.sh", "backup.sh"):
        source = (ROOT / "server/deploy" / script).read_text(encoding="utf-8")
        parser = re.search(r"^parse_args\(\) \{(.*?)^\}", source, re.M | re.S)
        assert parser is not None, script
        taken |= set(re.findall(r"--[a-z-]+", parser[1]))
    module = "server/synapse-modules/usir_synapse"
    for program in (f"{module}/auth/admin_cli.py", "tools/gen_constants.py"):
        source = (ROOT / program).read_text(encoding="utf-8")
        taken |= set(re.findall(r'add_argument\(\s*"(--[a-z-]+)"', source))
    named = set(re.findall(r"(?<![\w-])--[a-z][a-z-]*", RUNBOOK))
    assert {"--domain", "--android-release", "--name", "--release"} <= named
    assert named <= taken

    constants = yaml.safe_load((ROOT / "contracts/constants.yaml").read_text(encoding="utf-8"))
    to_fill_in = {c["name"] for c in constants["constants"] if c.get("placeholder")}
    assert to_fill_in <= set(re.findall(r"`([a-z_]+)`", RUNBOOK))


def test_the_runbook_names_settings_with_the_defaults_they_have() -> None:
    api = FakeModuleApi()
    module = UsirModule(UsirModule.parse_config(None), api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    settings = config_body(module.ctx.tunables)["values"]
    named = set(re.findall(r"\b(?:auth|governance|media|relay)\.[a-z_]+", RUNBOOK))
    assert "auth.invite_code_required" in named
    assert named <= set(settings)
    rows = re.findall(r"^ *\| `([a-z_.]+)` \| (\d+) \|", RUNBOOK, re.M)
    assert len(rows) == 4
    defaults = {key: int(value) for key, value in rows}
    defaults |= {"media.account_bytes": 5 << 30, "relay.daily_mib": 2048}
    defaults |= {"governance.appeal_period_days": 30}
    assert defaults == {key: settings[key]["default"] for key in defaults}


@pytest.mark.parametrize(
    ("row", "to_do", "page", "promise"),
    [
        (
            "举报",
            "一般 24 小时以内处理，要多查一查的最多 7 天",
            "rules",
            "一般 24 小时以内处理，要多查一查的最多 7 天",
        ),
        ("举报", "都在 24 小时以内", "child-safety", "收到以后 24 小时以内处理"),
        ("收信的邮箱", "儿童安全的 24 小时以内有人看", "child-safety", "24 小时以内有人看"),
        ("收信的邮箱", "48 小时以内隔离或者删掉", "rules", "48 小时以内隔离或者删掉"),
        ("收信的邮箱", "在解散以前答复", "appeals", "在解散以前答复"),
        ("收信的邮箱", "14 天内答复", "appeals", "14 天内答复"),
        ("收信的邮箱", "一个月以内答复", "privacy", "一个月以内答复"),
        ("收信的邮箱", "别的信一般 7 天以内答复", "help", "一般 7 天以内答复"),
        (
            "核实了的伤害未成年人的内容",
            "报给 NCMEC（`report.cybertip.org`）",
            "child-safety",
            "报告给 NCMEC",
        ),
        ("来信", "处理完 90 天以后删掉", "privacy", "处理完以后 90 天。"),
        ("备份", "最多留 30 天", "privacy", "官方服务器的备份最多留 30 天"),
        ("改动以前", "提前 30 天", "rules", "至少提前 30 天"),
        ("改动以前", "提前 30 天", "privacy", "至少提前 30 天"),
        ("改动以前", "提前 90 天", "rules", "至少提前 90 天"),
    ],
)
def test_the_runbook_names_what_the_website_promises(
    row: str, to_do: str, page: str, promise: str
) -> None:
    text = (ROOT / f"web/site/content/zh/{page}.md").read_text(encoding="utf-8")
    assert promise in text
    (kept,) = re.findall(rf"^ *\| {row} \| (.+) \|$", RUNBOOK, re.M)
    assert to_do in kept
