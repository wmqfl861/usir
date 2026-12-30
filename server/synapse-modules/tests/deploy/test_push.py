# SPDX-License-Identifier: AGPL-3.0-only
"""The push gateway of the official server (docs/adr/0012-push-gateway.md): the options of
install.sh, what it writes for Sygnal and the ingress proxy, and what gets into the log.

tests/e2e/wp1/push_gateway.sh sends pushes through a real one.
"""

from __future__ import annotations

import base64
import json
import re
import runpy
import subprocess
import sys
from pathlib import Path
from types import ModuleType, SimpleNamespace
from typing import Any
from urllib.parse import urlsplit

import pytest
import yaml
from cryptography.hazmat.primitives.asymmetric import ec, rsa
from cryptography.hazmat.primitives.serialization import (
    Encoding,
    NoEncryption,
    PrivateFormat,
    PublicFormat,
    load_pem_private_key,
)

from tests.deploy.scripts import DEPLOY, ROOT, ROOT_CERTIFICATES, bash, configure, constants
from usir_synapse.common.constants import (
    APP_ID,
    PUSH_GATEWAY_URL,
    PUSH_SERVICES,
    PUSH_VAPID_PUBLIC_KEY,
)

PUSH = "push.example.org"
VAPID = "secrets/push/vapid_private_key.pem"
APNS = "secrets/push/apns_key.p8"
APNS_IDS = ("--push-apns-key-id", "ABCDE12345", "--push-apns-team-id", "TEAM567890")
WEBPUSH = "usir_push_urgency.HighUrgencyWebpushPushkin"


def pem(key: ec.EllipticCurvePrivateKey | rsa.RSAPrivateKey) -> str:
    raw = key.private_bytes(Encoding.PEM, PrivateFormat.PKCS8, NoEncryption())
    return raw.decode("ascii")


@pytest.fixture
def keys(tmp_path: Path) -> dict[str, Path]:
    """Key files as Google and Apple hand them out, made here."""
    directory = tmp_path / "keys"
    directory.mkdir()
    google = {
        "type": "service_account",
        "project_id": "example-push-1",
        "private_key_id": "0" * 40,
        "private_key": pem(rsa.generate_private_key(65537, 2048)),
        "client_email": "push@example-push-1.iam.gserviceaccount.com",
        "token_uri": "https://oauth2.googleapis.com/token",
    }
    files = {
        "fcm": json.dumps(google, indent=2),
        "apns": pem(ec.generate_private_key(ec.SECP256R1())),
        "apns_rsa": pem(rsa.generate_private_key(65537, 2048)),
        "apns_p384": pem(ec.generate_private_key(ec.SECP384R1())),
    }
    for name, text in files.items():
        (directory / name).write_text(text, encoding="utf-8")
    return {name: directory / name for name in files}


def apps(home: Path) -> dict[str, dict[str, Any]]:
    config = yaml.safe_load((home / "config/push.yaml").read_text(encoding="utf-8"))
    found: dict[str, dict[str, Any]] = config["apps"]
    return found


def env(home: Path) -> dict[str, str]:
    lines = (home / ".env").read_text(encoding="utf-8").splitlines()
    return dict(re.findall(r"^([A-Z_]+)='(.*)'$", "\n".join(lines), re.M))


def test_a_server_without_a_gateway_has_none_of_it(tmp_path: Path) -> None:
    done = configure(tmp_path)
    assert done.returncode == 0, done.stderr
    assert not (tmp_path / "config/push.yaml").exists()
    assert not (tmp_path / "config/usir_push_log.py").exists()
    assert not (tmp_path / "config/usir_push_urgency.py").exists()
    site = (tmp_path / "config/push.caddy").read_text(encoding="utf-8")
    assert all(line.startswith("#") for line in site.splitlines())
    assert not list((tmp_path / "secrets/push").iterdir())
    assert env(tmp_path)["COMPOSE_PROFILES"] == "" and env(tmp_path)["USIR_PUSH_DOMAIN"] == ""


def test_a_gateway_without_an_apple_key(tmp_path: Path) -> None:
    done = configure(tmp_path, "--push-domain", "Push.example.org")
    assert done.returncode == 0, done.stderr
    # Both Android app IDs are web push through the same pushkin; no Apple key, no ios.
    assert apps(tmp_path) == {
        f"{APP_ID}.unifiedpush": {
            "type": WEBPUSH,
            "vapid_private_key": "/run/usir/vapid_private_key.pem",
            "vapid_contact_email": "postmaster@hs1.example.org",
            "allowed_endpoints": [
                "updates.push.services.mozilla.com",
                "fcm.googleapis.com",
                "ntfy.sh",
                "up.conversations.im",
            ],
            "ttl": 3 * 24 * 3600,
        },
        f"{APP_ID}.android": {
            "type": WEBPUSH,
            "vapid_private_key": "/run/usir/vapid_private_key.pem",
            "vapid_contact_email": "postmaster@hs1.example.org",
            "allowed_endpoints": ["fcm.googleapis.com"],
            "ttl": 3 * 24 * 3600,
        },
    }
    site = (tmp_path / "config/push.caddy").read_text(encoding="utf-8")
    assert site == (DEPLOY / "ingress/push.caddy").read_text(encoding="utf-8")
    # The pushkin modules are installed next to the config, byte for byte, so the bind
    # mounts in compose.yaml find a file (not an empty dir) and Sygnal can import them.
    for module in ("usir_push_log.py", "usir_push_urgency.py"):
        assert (tmp_path / "config" / module).read_text(encoding="utf-8") == (
            DEPLOY / "push" / module
        ).read_text(encoding="utf-8")
    # Compose reads both: which services there are, and the name for the ingress proxy.
    stored = env(tmp_path)
    assert (stored["COMPOSE_PROFILES"], stored["USIR_PUSH_DOMAIN"]) == ("push", PUSH)
    # The defaults are not written down: those of a later version apply to it.
    assert stored["USIR_PUSH_ENDPOINTS"] == stored["USIR_PUSH_CONTACT"] == ""

    # The app needs the public half of the key that is in the file.
    key = load_pem_private_key((tmp_path / VAPID).read_bytes(), None)
    assert isinstance(key, ec.EllipticCurvePrivateKey) and isinstance(key.curve, ec.SECP256R1)
    point = key.public_key().public_bytes(Encoding.X962, PublicFormat.UncompressedPoint)
    printed = re.search(r"VAPID 公钥 +(\S+)$", done.stdout, re.M)
    assert printed is not None
    assert printed.group(1) == base64.urlsafe_b64encode(point).rstrip(b"=").decode()
    assert "https://push.example.org/_matrix/push/v1/notify" in done.stdout
    assert (tmp_path / VAPID).stat().st_mode & 0o777 == 0o400

    # The next run changes none of it, and never makes the key again.
    before = (tmp_path / VAPID).read_bytes()
    assert configure(tmp_path).returncode == 0
    assert (tmp_path / VAPID).read_bytes() == before and set(apps(tmp_path)) == {
        f"{APP_ID}.unifiedpush",
        f"{APP_ID}.android",
    }
    (tmp_path / VAPID).unlink()
    lost = configure(tmp_path)
    assert lost.returncode == 1 and "USIR_PUSH_VAPID_KEY" in lost.stderr
    assert not (tmp_path / VAPID).exists()


def test_the_gateway_trusts_the_certificates_that_synapse_trusts(tmp_path: Path) -> None:
    """Those in its own image are as old as the image, and some of them are not to be trusted
    any more (issue #828). compose.yaml puts these in their place."""
    trusted = tmp_path / "config/push-certs/ca-certificates.crt"
    assert configure(tmp_path).returncode == 0 and not trusted.parent.exists()
    assert configure(tmp_path, "--push-domain", PUSH).returncode == 0
    assert trusted.read_text(encoding="utf-8") == ROOT_CERTIFICATES
    # The gateway's user is not the owner.
    assert [path.stat().st_mode & 0o777 for path in (trusted.parent, trusted)] == [0o755, 0o644]

    later = ROOT_CERTIFICATES.replace("AAAA", "BBBB")  # with the next version of Synapse
    assert configure(tmp_path, roots=later).returncode == 0
    assert trusted.read_text(encoding="utf-8") == later
    none = configure(tmp_path, roots="")
    assert none.returncode == 1 and "没有取到根证书" in none.stderr
    assert trusted.read_text(encoding="utf-8") == later

    assert configure(tmp_path, "--push-domain", "").returncode == 0
    assert not trusted.parent.exists()


def test_the_closing_notes_compare_the_gateway_with_what_the_app_has(tmp_path: Path) -> None:
    """The app asks every homeserver to push to the gateway that is built into it, and its
    Android phones bind their addresses to that gateway's key."""
    elsewhere = configure(tmp_path, "--push-domain", PUSH).stdout
    assert f"App 里写的地址是 {PUSH_GATEWAY_URL}，和这里的不同" in elsewhere

    here = urlsplit(PUSH_GATEWAY_URL).hostname or ""
    made = configure(tmp_path, "--push-domain", here).stdout
    assert "App 里写的地址" not in made and "App 里写的 VAPID 公钥不是这一个" in made

    # What the app of a later version has in it: the key that was printed.
    (key,) = re.findall(r"VAPID 公钥 +(\S+)$", made, re.M)
    later = tmp_path / "later/web/shared/constants.ts"
    later.parent.mkdir(parents=True)
    now = (ROOT / "web/shared/constants.ts").read_text(encoding="utf-8")
    later.write_text(now.replace(PUSH_VAPID_PUBLIC_KEY, key), encoding="utf-8")
    done = bash(
        "install.sh",
        ("vapid_public_key", "built_in", "push_summary"),
        "push_summary",
        env={
            "root": str(tmp_path / "later"),
            "HOME_DIR": str(tmp_path),
            "PUSH_DOMAIN": here,
            "PUSH_APP_ID": "",
            "HAS_APNS": "0",
        },
    )
    assert done.returncode == 0, done.stderr
    assert key in done.stdout and "App 里写的" not in done.stdout


def test_the_android_apps_are_web_push_and_apple_needs_a_key(
    tmp_path: Path, keys: dict[str, Path]
) -> None:
    home = tmp_path / "home"
    options = ("--push-domain", PUSH, "--push-app-id", "org.example.my_app")
    apns = ("--push-apns-key-file", str(keys["apns"]))
    done = configure(home, *options, *apns, *APNS_IDS)
    assert done.returncode == 0, done.stderr
    configured = apps(home)
    # Android reaches Google's push service as web push, with the gateway's own VAPID
    # key and no Firebase; only that one endpoint.
    assert configured["org.example.my_app.android"] == {
        "type": WEBPUSH,
        "vapid_private_key": "/run/usir/vapid_private_key.pem",
        "vapid_contact_email": "postmaster@hs1.example.org",
        "allowed_endpoints": ["fcm.googleapis.com"],
        "ttl": 3 * 24 * 3600,
    }
    assert configured["org.example.my_app.unifiedpush"]["type"] == WEBPUSH
    ios = {
        "type": "apns",
        "platform": "production",
        "keyfile": "/run/usir/apns_key.p8",
        "key_id": "ABCDE12345",
        "team_id": "TEAM567890",
        "topic": "org.example.my_app",
        "push_type": "alert",
        "send_badge_counts": False,
    }
    assert configured["org.example.my_app.ios"] == ios
    assert configured["org.example.my_app.ios.sandbox"] == {**ios, "platform": "sandbox"}
    assert len(configured) == 4

    # The Apple key is a file of its own, as it came, not in what everyone can read.
    assert (home / APNS).read_bytes() == keys["apns"].read_bytes()
    assert {(home / name).stat().st_mode & 0o777 for name in (APNS, VAPID)} == {0o400}
    everything = (home / ".env", *(home / "config").rglob("*"))
    readable = "".join(path.read_text(encoding="utf-8") for path in everything if path.is_file())
    assert "PRIVATE KEY" not in readable + done.stdout + done.stderr
    assert env(home)["USIR_PUSH_APNS_KEY_ID"] == "ABCDE12345"

    # Kept by the next run; Apple taken away by an empty key, all by an empty domain:
    # but the gateway's own key, which every phone's subscription depends on.
    assert configure(home).returncode == 0
    assert apps(home) == configured
    assert configure(home, "--push-apns-key-file", "").returncode == 0
    assert "org.example.my_app.ios" not in apps(home) and len(apps(home)) == 2
    assert not (home / APNS).exists()
    vapid = (home / VAPID).read_bytes()
    assert configure(home, "--push-domain", "").returncode == 0
    assert [path.name for path in (home / "secrets/push").iterdir()] == ["vapid_private_key.pem"]
    assert not (home / "config/push.yaml").exists() and env(home)["COMPOSE_PROFILES"] == ""
    assert configure(home, "--push-domain", PUSH).returncode == 0
    assert (home / VAPID).read_bytes() == vapid
    assert set(apps(home)) == {f"{APP_ID}.unifiedpush", f"{APP_ID}.android"}


def test_the_push_services_can_be_chosen_but_never_be_all(tmp_path: Path) -> None:
    chosen = "*.push.example.org,push.example.net:8443"
    done = configure(tmp_path, "--push-domain", PUSH, "--push-endpoints", chosen)
    assert done.returncode == 0, done.stderr
    assert apps(tmp_path)[f"{APP_ID}.unifiedpush"]["allowed_endpoints"] == chosen.split(",")
    # Sygnal takes an empty list for "everywhere": an empty value means the default ones.
    assert configure(tmp_path, "--push-endpoints", "").returncode == 0
    default = constants("install.sh", "DEFAULT_PUSH_ENDPOINTS").partition("=")[2].split(",")
    assert apps(tmp_path)[f"{APP_ID}.unifiedpush"]["allowed_endpoints"] == default
    # The app compares a phone's push service with the same list before it registers.
    assert default == list(PUSH_SERVICES)


@pytest.mark.parametrize(
    ("options", "says"),
    [
        (("--push-domain", "push"), "--push-domain"),
        (("--push-domain", "hs1.example.org"), "--push-domain"),
        (("--push-domain", "https://push.example.org"), "--push-domain"),
        (("--push-app-id", "org.usir.app"), "--push-domain"),
        (("--push-domain", PUSH, "--push-app-id", "org.usir.*"), "--push-app-id"),
        (("--push-domain", PUSH, "--push-app-id", "usir"), "--push-app-id"),
        *(
            (("--push-domain", PUSH, "--push-endpoints", endpoints), "--push-endpoints")
            for endpoints in (
                "*",
                "*.org",
                "ntfy.*",
                "*ntfy.sh",
                "a.*.example.org",
                "localhost",
                "localhost:8008",
                "127.0.0.1",
                "10.0.0.1:80",
                "[::1]:80",
                "https://ntfy.sh",
                "ntfy.sh/topic",
                "ntfy.sh:0",
                "ntfy.sh:65536",
                "ntfy.sh:",
                "ntfy.sh:80:90",
                "ntfy.sh,,example.org",
                "ntfy.sh,",
                "ntfy.sh, example.org",
                'ntfy.sh","*',
                "user@ntfy.sh",
                ",".join(f"push{n}.example.org" for n in range(51)),
            )
        ),
        (("--push-domain", PUSH, "--push-contact", "nobody"), "--push-contact"),
        (("--push-domain", PUSH, "--push-contact", 'a"b@example.org'), "--push-contact"),
        (("--push-domain", PUSH, "--push-apns-key-file", "{fcm}", *APNS_IDS), "--push-apns-key"),
        (("--push-domain", PUSH, "--push-apns-key-file", "{apns_rsa}", *APNS_IDS), ".p8"),
        (("--push-domain", PUSH, "--push-apns-key-file", "{apns_p384}", *APNS_IDS), ".p8"),
        (("--push-domain", PUSH, "--push-apns-key-file", "{apns}"), "--push-apns-key-id"),
        (
            ("--push-domain", PUSH, "--push-apns-key-file", "{apns}", *APNS_IDS[:3], "short"),
            "--push-apns-team-id",
        ),
        (("--push-domain", PUSH, *APNS_IDS), "--push-apns-key-file"),
    ],
)
def test_wrong_values_stop_before_anything_is_written(
    tmp_path: Path, keys: dict[str, Path], options: tuple[str, ...], says: str
) -> None:
    home = tmp_path / "home"
    files = {f"{{{name}}}": str(path) for name, path in keys.items()}
    done = configure(home, *(files.get(option, option) for option in options))
    assert done.returncode == 2, done.stdout + done.stderr
    assert says in done.stderr
    assert not list((home / "config").iterdir()) and not list((home / "secrets/push").iterdir())


def test_the_default_app_is_the_one_of_the_contract() -> None:
    assert constants("install.sh", "DEFAULT_PUSH_APP_ID") == f"DEFAULT_PUSH_APP_ID={APP_ID}"
    # What install.sh --help and the README say about the option.
    help_text = (DEPLOY / "install.sh").read_text(encoding="utf-8")
    assert f"推送网关给哪个 App 推送，默认 {APP_ID}\n" in help_text
    readme = (DEPLOY / "README.md").read_text(encoding="utf-8").splitlines()
    [row] = [line for line in readme if line.startswith("| `--push-app-id ID` |")]
    assert f"默认 `{APP_ID}`。" in row


def test_the_gateway_runs_apart_from_the_other_services() -> None:
    compose = yaml.safe_load((DEPLOY / "compose.yaml").read_text(encoding="utf-8"))
    service = compose["services"]["push"]
    uid = constants("install.sh", "PUSH_UID").partition("=")[2]
    port = constants("install.sh", "PUSH_PORT").partition("=")[2]
    # Only where install.sh turns the profile on.
    assert service["profiles"] == ["push"]
    # Its requests go where a request says: not from the host's network, where they
    # would reach the services on 127.0.0.1.
    assert service["networks"] == ["push"] and "network_mode" not in service
    assert service["ports"] == [f"127.0.0.1:{port}:{port}"]
    assert service["user"] == f"{uid}:{uid}" and uid != "0"
    assert service["read_only"] is True and service["cap_drop"] == ["ALL"]
    assert service["security_opt"] == ["no-new-privileges:true"]
    mounts = dict(volume.split(":")[:2] for volume in service["volumes"])
    assert all(volume.endswith(":ro") for volume in service["volumes"])
    assert mounts["./secrets/push"] == "/run/usir"
    assert mounts["./config/push.yaml"] == service["environment"]["SYGNAL_CONF"]
    # Over all root certificates of its image, not beside them.
    assert mounts["./config/push-certs"] == "/etc/ssl/certs"
    # The high-urgency pushkin module is loaded from the config dir.
    assert "./config/usir_push_urgency.py:/config/usir_push_urgency.py:ro" in service["volumes"]
    assert service["environment"]["PYTHONPATH"] == "/config"
    assert sygnal()["http"] == {"bind_addresses": ["0.0.0.0"], "port": int(port)}  # noqa: S104
    # The ingress proxy gets the name and the site.
    ingress = compose["services"]["ingress"]
    assert "./config/push.caddy:/etc/caddy/push.caddy:ro" in ingress["volumes"]
    assert ingress["environment"]["USIR_PUSH_DOMAIN"] == "${USIR_PUSH_DOMAIN:-}"
    caddyfile = (DEPLOY / "ingress/Caddyfile").read_text(encoding="utf-8")
    assert "\nimport push.caddy\n" in caddyfile


@pytest.mark.parametrize(
    "line",
    [
        "{$USIR_PUSH_DOMAIN} {",
        "import tls_{$USIR_TLS}",
        "method POST",
        "path /_matrix/push/v1/notify",
        "max_size 8KB",
        "reverse_proxy 127.0.0.1:5000 {",
        "import no_forwarding_headers",
        'respond `{"errcode":"M_UNRECOGNIZED","error":"Unrecognized request"}` 404',
    ],
)
def test_the_site_of_the_gateway_has_one_path(line: str) -> None:
    site = (DEPLOY / "ingress/push.caddy").read_text(encoding="utf-8")
    lines = [one.strip() for one in site.splitlines() if not one.strip().startswith("#")]
    assert lines.count(line) == 1
    assert site.count("reverse_proxy") == 1 and "log" not in " ".join(lines)


# -- the log --------------------------------------------------------------------------

KEY = "BNcRdreALRFXTkOOUHK1EtK2wtaz5Ry4YfYCA_0QTpQtUbVlUls0VJXg7A8u-Ts1XbjhazAkj7I99e8QcYP7DkM"
ENDPOINT = "https://push.example.net/upAbCdEf123456"


def sygnal() -> Any:
    return yaml.safe_load((DEPLOY / "push/sygnal.yaml").read_text(encoding="utf-8"))


def logged(program: str) -> list[str]:
    """What the gateway's logging settings make of the records of ``program``, in a
    process of its own, as Sygnal sets them up."""
    prelude = """
import logging, logging.config, sys, yaml
with open(sys.argv[1], encoding="utf-8") as file:
    logging.config.dictConfig(yaml.safe_load(file)["log"]["setup"])
class NotificationDispatchException(Exception):
    pass
NotificationDispatchException.__module__ = "sygnal.exceptions"
http = logging.getLogger("sygnal.http")
webpush = logging.getLogger("sygnal.webpushpushkin")
def failing(log, message, error):
    try:
        raise error
    except Exception:
        log(message, exc_info=True)
"""
    done = subprocess.run(  # noqa: S603 - this Python with test values
        [sys.executable, "-c", prelude + program, str(DEPLOY / "push/sygnal.yaml")],
        env={"PYTHONPATH": str(DEPLOY / "push"), "PYTHONDONTWRITEBYTECODE": "1"},
        capture_output=True,
        text=True,
        check=True,
    )
    assert done.stdout == ""
    return [line.partition(" - ")[2] for line in done.stderr.splitlines()]


def test_the_log_says_what_the_operator_has_to_know() -> None:
    assert logged(f"""
failing(http.warning, "[1] Failed to dispatch notification.",
        NotificationDispatchException("403 InvalidProviderToken"))
http.warning("[2] Got notification for unknown app ID %s", "org.example.other")
webpush.warning("webpush request failed for pushkey %s; %s responded with %d: %s",
                "{KEY}", "push.example.net", 503, "try {ENDPOINT} later")
""") == [
        "sygnal.http - WARNING - [1] Failed to dispatch notification."
        " NotificationDispatchException: 403 InvalidProviderToken",
        "sygnal.http - WARNING - [2] Got notification for unknown app ID org.example.other",
        "sygnal.webpushpushkin - WARNING - push service push.example.net answered 503",
    ]


def test_the_log_names_no_phone_and_no_message() -> None:
    lines = logged(f"""
failing(http.error, "[1] Exception whilst dispatching notification.",
        ValueError("Invalid URI b'{ENDPOINT} '"))
webpush.warning("Rejecting pushkey %s; subscription is invalid on %s: %d: %s",
                "{KEY}", "push.example.net", 410, "")
webpush.warning("Rejecting pushkey; subscription info incomplete or invalid "
                "(p256dh: %s, endpoint: %r, auth: %r)", "{KEY}", "{ENDPOINT}", None)
webpush.error("push gateway %s is not in allowed_endpoints, blocking request", "my.example.org")
for name in ("sygnal.apnspushkin",):
    logging.getLogger(name).info("Sending (attempt 0) => %s room:%s, event:%s", "{KEY}", "!r", "$e")
    logging.getLogger(name).warning("Temporary failure, will retry in 10 seconds")
logging.getLogger("sygnal.access").info("Handled request: %s", "203.0.113.7")
logging.getLogger("twisted").info("Starting factory %s", "{ENDPOINT}")
http.warning("[2] Got notification for unknown app ID %s", "x\\n" * 4000)
""")
    assert lines[0] == (
        "sygnal.http - ERROR - [1] Exception whilst dispatching notification. ValueError"
    )
    # One line, and not as long as the request was.
    assert len(lines) == 2 and len(lines[1]) < 600


# -- what the server hears ------------------------------------------------------------


def webpush_pushkin(monkeypatch: pytest.MonkeyPatch) -> Any:
    """The class that install.sh names for the Android apps, on top of a made-up Sygnal whose
    ``_handle_response`` returns what that of 0.17.0 does. tests/e2e/wp1/push_gateway.py asks
    the real one."""

    class WebpushPushkin:
        def __init__(self, name: str, sygnal: Any, config: Any) -> None:
            pass

        def _handle_response(self, response: Any, *_: str) -> bool:
            return response.code in (404, 410)

    made_up = {
        "sygnal": {},
        "sygnal.exceptions": {
            "NotificationDispatchException": type("NotificationDispatchException", (Exception,), {})
        },
        "sygnal.webpushpushkin": {
            "HttpDelayedRequest": object,
            "HttpRequestFactory": object,
            "WebpushPushkin": WebpushPushkin,
        },
    }
    for name, members in made_up.items():
        module = ModuleType(name)
        vars(module).update(members)
        monkeypatch.setitem(sys.modules, name, module)
    module_name, _, class_name = WEBPUSH.partition(".")
    path = DEPLOY / f"push/{module_name}.py"
    return runpy.run_path(str(path))[class_name]("the app", None, {})


def test_a_push_that_the_push_service_does_not_take_is_tried_again(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The homeserver tries again what fails, and forgets a phone whose push key comes back."""
    pushkin = webpush_pushkin(monkeypatch)

    def says(code: int) -> bool | str:
        answer = SimpleNamespace(code=code)
        try:
            return bool(pushkin._handle_response(answer, "", KEY, "push.example.net"))
        except Exception as e:
            return f"{type(e).__name__}: {e}"

    assert [says(code) for code in (200, 201, 202)] == [False] * 3
    assert [says(code) for code in (404, 410)] == [True] * 2
    for code in (307, 400, 401, 403, 413, 429, 500, 503):
        assert says(code) == f"NotificationDispatchException: {code}"


@pytest.mark.parametrize(
    ("running", "push", "taken", "stops"),
    [
        ("", "", "5000", ""),
        ("", PUSH, "5000", "TCP 5000"),
        ("", "", "443", "TCP 443"),
        ("usir", "", "443 5000", ""),
        ("usir", PUSH, "443 5000", "TCP 5000"),
        ("usir push", PUSH, "443 5000", ""),
    ],
)
def test_the_gateways_port_is_checked_when_it_is_new(
    running: str, push: str, taken: str, stops: str
) -> None:
    """Our own containers hold their ports; a gateway that is only now turned on does not
    have its own yet, although the others run."""
    done = bash(
        "install.sh",
        ("port_taken", "check_ports"),
        f"""
{constants("install.sh", "TCP_PORTS", "UDP_PORTS", "PUSH_PORT", "DIRECTORY_PORT")}
docker() {{
  local wanted=usir
  [[ $* != *service=push* ]] || wanted=push
  if [[ " {running} " == *" $wanted "* ]]; then echo container; fi
}}
ss() {{
  local port
  [[ $* == *--tcp* ]] || return 0
  for port in {taken}; do echo "LISTEN 0 511 0.0.0.0:$port 0.0.0.0:* "; done
}}
check_ports
""",
        env={"PUSH_DOMAIN": push, "DIRECTORY_DOMAIN": ""},
    )
    assert done.returncode == (1 if stops else 0), done.stderr
    assert (f"{stops}。" in done.stderr) if stops else done.stderr == ""
