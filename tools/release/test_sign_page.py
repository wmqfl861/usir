# SPDX-License-Identifier: AGPL-3.0-only
"""The signing page (sign.html) in a real browser: what the project owner does on it, the
vectors of contracts/testvectors/, and that a key file opens without the page too.

    pip install -r tools/release/requirements.txt
    python3 -m pytest -q tools/release

USIR_BROWSERS names the browsers, separated by commas: chromium (the default; that of the
development containers, or else Chrome), firefox and webkit, the engine of Safari, both
from `playwright install`, and msedge.
"""

from __future__ import annotations

import base64
import functools
import hashlib
import http.server
import json
import os
import re
import subprocess
import sys
import threading
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import pytest
from cryptography.exceptions import InvalidTag
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.pbkdf2 import PBKDF2HMAC
from nacl.signing import VerifyKey
from playwright.sync_api import Browser, Page, Playwright, expect, sync_playwright

HERE = Path(__file__).resolve().parent
SIGN_PAGE = HERE / "sign.html"
VECTORS = HERE.parents[1] / "contracts" / "testvectors"
#: Where the development containers have it.
INSTALLED = Path("/opt/pw-browsers/chromium")
#: The one that comes with macOS is LibreSSL, which knows no -rawin.
OPENSSL = "/opt/homebrew/opt/openssl@3/bin/openssl" if sys.platform == "darwin" else "openssl"
#: What is in front of the 32 bytes of a key in PKCS #8 and in SubjectPublicKeyInfo (RFC 8410).
PKCS8, SPKI = bytes.fromhex("302e020100300506032b657004220420"), bytes.fromhex("302a300506032b6570032100")

RELEASE = {
    "v": 1,
    "ctx": "usir:android-release:v1",
    "version_code": 12,
    "version_name": "1.2.0",
    "url": "https://usir.example/android/usir-1.2.0.apk",
    "sha256": "ab" * 32,
    "size": 52428800,
    "min_version_code": 9,
    "notes": {"zh-Hans": "修好了<b>两处</b>错误\n更省电", "en": "Two fixes\nLess power"},
    "ts": 1798000000000,
}


def b64url(text: str) -> bytes:
    return base64.urlsafe_b64decode(text + "=" * (-len(text) % 4))


def canonical(value: Any) -> str:
    """Enough for what these tests sign: no key above U+FFFF, no float."""
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), sort_keys=True)


def agree(page: Page, line: str, expected: str, public_key: str) -> bool:
    """Whether the page has signed what it should have. Apple's library, which Safari on a Mac
    signs with, mixes random bytes in: there every signature is another one, and valid."""
    if not (page.context.browser.browser_type.name == "webkit" and sys.platform == "darwin"):
        return line == expected
    signed = json.loads(line)
    sig = signed.pop("sig")
    VerifyKey(b64url(public_key)).verify(canonical(signed).encode(), b64url(sig))
    return line == canonical({**json.loads(expected), "sig": sig})


def check_code(value: dict[str, Any]) -> str:
    unsigned = {name: field for name, field in value.items() if name != "sig"}
    return hashlib.sha256(canonical(unsigned).encode()).hexdigest()


def key_file(key: dict[str, str], purpose: str, passphrase: str) -> str:
    """The file of a key of the test vectors, made as README.md describes it. The passphrase
    has no capitals, spaces or hyphens."""
    rest = {
        "format": "usir-signing-key-v1",
        "purpose": purpose,
        "spare": False,
        "created": "2027-01-10",
        "public_key": key["public_key"],
        "kdf": "PBKDF2-HMAC-SHA256",
        "rounds": 1000,
        "salt": "AAECAwQFBgcICQoLDA0ODw",
        "cipher": "AES-256-GCM",
        "nonce": "AAECAwQFBgcICQoL",
    }
    secret = PBKDF2HMAC(hashes.SHA256(), 32, b64url(rest["salt"]), rest["rounds"]).derive(passphrase.encode())
    pkcs8 = PKCS8 + b64url(key["seed"])
    sealed = AESGCM(secret).encrypt(b64url(rest["nonce"]), pkcs8, canonical(rest).encode())
    return json.dumps({**rest, "private_key": base64.urlsafe_b64encode(sealed).decode().rstrip("=")})


def vectors(name: str) -> dict[str, Any]:
    return json.loads((VECTORS / f"{name}.json").read_text(encoding="utf-8"))


@pytest.fixture(scope="session")
def playwright() -> Iterator[Playwright]:
    with sync_playwright() as playwright:
        yield playwright


@pytest.fixture(scope="session", params=os.environ.get("USIR_BROWSERS", "chromium").split(","))
def browser_name(request: pytest.FixtureRequest) -> str:
    return request.param


def installed(name: str) -> dict[str, Any]:
    """Where Playwright finds a browser that it did not install itself."""
    if name == "chromium" and INSTALLED.exists():
        return {"executable_path": INSTALLED}
    return {"channel": "chrome" if name == "chromium" else name}


@pytest.fixture(scope="session")
def browser(browser_name: str, playwright: Playwright) -> Iterator[Browser]:
    if browser_name in ("firefox", "webkit"):
        browser = getattr(playwright, browser_name).launch()
    else:
        browser = playwright.chromium.launch(**installed(browser_name))
    print(f"{browser_name} {browser.version}")
    yield browser
    browser.close()


@pytest.fixture
def page(browser: Browser) -> Iterator[Page]:
    page = browser.new_page()
    asked: list[str] = []
    wrong: list[str] = []
    page.on("request", lambda request: asked.append(request.url))
    page.on("pageerror", lambda error: wrong.append(str(error)))
    page.on("console", lambda message: wrong.append(message.text))
    page.goto(SIGN_PAGE.as_uri())
    yield page
    # A key file is saved from a blob: of the page. Firefox does not report files.
    assert {url for url in asked if not url.startswith("blob:")} <= {SIGN_PAGE.as_uri()}
    assert wrong == []
    page.close()


class Owner:
    """What the owner does on the page."""

    def __init__(self, page: Page, folder: Path) -> None:
        self.page, self.folder = page, folder

    def create(self, purpose: str = "android", spare: str = "no") -> tuple[Path, str]:
        page = self.page
        if not page.locator("details").get_attribute("open"):
            page.locator("details").evaluate("(details) => { details.open = true; }")
        if page.is_visible("#another"):
            page.click("#another")
        page.check(f'input[name="purpose"][value="{purpose}"]')
        page.check(f'input[name="spare"][value="{spare}"]')
        passphrase = page.inner_text("#new-passphrase")
        with page.expect_download() as download:
            page.click("#create")
        file = self.folder / download.value.suggested_filename
        download.value.save_as(file)
        expect(page.locator("#created")).to_contain_text(f"存成了 {file.name}")
        return file, passphrase

    def open(self, file: Path, passphrase: str) -> str:
        self.page.set_input_files("#key-file", file)
        self.page.fill("#passphrase", passphrase)
        self.page.click("#open")
        expect(self.page.locator("#open")).to_be_enabled()
        return self.page.inner_text("#opened")

    def paste(self, text: str) -> str:
        self.page.fill("#object", text)
        return self.page.inner_text("#review")

    def sign(self, value: dict[str, Any]) -> str:
        """The signed line, for what somebody else has looked at."""
        self.paste(json.dumps(value, indent=2))
        self.page.fill("#check-code", check_code(value))
        expect(self.page.locator("#compared")).to_have_text("对得上：要签的就是安全评审看过的那一份。")
        self.page.click("#sign")
        expect(self.page.locator("#outcome")).to_have_text("签好了，已经用公钥核对过。")
        return self.page.input_value("#signed")


@pytest.fixture
def owner(page: Page, tmp_path: Path) -> Owner:
    return Owner(page, tmp_path)


# ---- What is signed ------------------------------------------------------------------


@pytest.mark.parametrize("case", vectors("signing/canonical-json")["cases"], ids=lambda case: case["id"])
def test_canonical_json(page: Page, case: dict[str, Any]) -> None:
    answer = page.evaluate(
        """(text) => {
          try { return canonical(parse(text)); }
          catch (e) { if (e instanceof Refused) return null; throw e; }
        }""",
        case["input"],
    )
    assert answer == case.get("canonical")


@pytest.mark.parametrize(
    "text",
    ["", "{", '{"a":1', '{"a":1,}', '{"a":[1,]}', '{"a" 1}', "{a:1}", '{"a":01}', '{"a":truee}']
    + ['{"a":"\n"}', '{"a":"\\x"}', '{"a":1}{}', "\ufeff{}", "“a”"],
)
def test_what_is_no_json(page: Page, text: str) -> None:
    refused = "(text) => { try { parse(text); return false; } catch (e) { return e instanceof Refused; } }"
    assert page.evaluate(refused, text)


def test_signatures(page: Page) -> None:
    data = vectors("signing/ed25519")
    keys = {key["id"]: key for key in data["keys"]}
    for case in data["sign"]:
        key = keys[case["key"]]
        signing_input, line = page.evaluate(
            """async ([pkcs8, publicKey, text]) => {
              const key = {
                signing: await crypto.subtle.importKey("pkcs8", fromBase64url(pkcs8), "Ed25519", false, ["sign"]),
                checking: await crypto.subtle.importKey("raw", fromBase64url(publicKey), "Ed25519", false, ["verify"]),
              };
              const object = parse(text);
              object.delete("sig");
              const input = canonical(object);
              object.set("sig", await signature(key, utf8(input)));
              return [input, canonical(object)];
            }""",
            [
                base64.urlsafe_b64encode(PKCS8 + b64url(key["seed"])).decode().rstrip("="),
                key["public_key"],
                json.dumps(case["object"], ensure_ascii=False),
            ],
        )
        assert signing_input == case["signing_input"], case["id"]
        assert agree(page, line, canonical(case["signed"]), key["public_key"]), case["id"]


# ---- What the owner does -------------------------------------------------------------


def test_from_a_new_key_to_a_signature(owner: Owner) -> None:
    file, passphrase = owner.create()
    assert re.fullmatch(r"usir-android-main-\d{4}-\d\d-\d\d-\d{6}\.json", file.name)
    assert re.fullmatch(r"([a-hjkmnp-z2-9]{4}-){3}[a-hjkmnp-z2-9]{4}", passphrase)
    public_key = json.loads(file.read_text())["public_key"]

    # As somebody may type it from paper.
    opened = owner.open(file, f"  {passphrase.upper().replace('-', ' ')} ")
    assert "打开了：签安卓 App 的版本，平时用的一把" in opened
    assert owner.page.input_value("#passphrase") == ""
    assert owner.page.input_value("#public-key") == public_key

    line = owner.sign(RELEASE)
    signed = json.loads(line)
    assert line == canonical(signed)
    sig = b64url(signed.pop("sig"))
    assert signed == RELEASE
    VerifyKey(b64url(public_key)).verify(canonical(RELEASE).encode(), sig)

    # As install.sh does it.
    (owner.folder / "key.pem").write_text(
        f"-----BEGIN PUBLIC KEY-----\n{base64.b64encode(SPKI + b64url(public_key)).decode()}\n-----END PUBLIC KEY-----\n"
    )
    (owner.folder / "signed").write_bytes(canonical(RELEASE).encode())
    (owner.folder / "sig").write_bytes(sig)
    command = f"{OPENSSL} pkeyutl -verify -pubin -inkey key.pem -rawin -in signed -sigfile sig"
    subprocess.run(command.split(), cwd=owner.folder, check=True, capture_output=True)

    # A signature that is there already is replaced.
    again = owner.sign({**RELEASE, "sig": "A" * 86})
    assert agree(owner.page, again, line, public_key)
    # Not every browser lets the page copy.
    owner.page.click("#copy-signed")
    expect(owner.page.locator("#copy-signed")).to_have_text(re.compile("已复制|已选中，按 Ctrl\\+C"))
    assert owner.page.evaluate("$('signed').selectionEnd - $('signed').selectionStart") == len(again)


def test_a_key_file_opens_without_the_page(owner: Owner) -> None:
    """With the code in README.md, in case that no browser runs the page any more."""
    (code,) = re.findall(r"```python\n(.*?)```", (HERE / "README.md").read_text(encoding="utf-8"), re.DOTALL)
    readme: dict[str, Any] = {}
    exec(code, readme)
    file, passphrase = owner.create("server", "yes")
    data = json.loads(file.read_text(encoding="utf-8"))
    assert (data["format"], data["purpose"], data["spare"]) == ("usir-signing-key-v1", "server", True)
    assert (data["kdf"], data["rounds"], data["cipher"]) == ("PBKDF2-HMAC-SHA256", 2_000_000, "AES-256-GCM")

    public_key = readme["open_key"](file, f" {passphrase.upper().replace('-', '')}\n").public_key()
    raw = public_key.public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw)
    assert raw == b64url(data["public_key"])
    with pytest.raises(InvalidTag):
        readme["open_key"](file, passphrase + "x")
    for change in ({"purpose": "android"}, {"spare": False}, {"public_key": "A" * 43}, {"rounds": 1}):
        file.write_text(json.dumps({**data, **change}), encoding="utf-8")
        with pytest.raises(InvalidTag):
            readme["open_key"](file, passphrase)


def test_the_vectors_of_server_releases(owner: Owner) -> None:
    data = vectors("server-release/manifest")
    keys = {key["id"]: key for key in data["keys"]}
    assert {case["object"]["ctx"] for case in data["sign"]} == {"usir:server-release:v1", "usir:server-release-keys:v1"}
    for case in data["sign"]:
        file = owner.folder / f"{case['key']}.json"
        file.write_text(key_file(keys[case["key"]], "server", "passphrase"))
        assert "打开了：签服务器的版本" in owner.open(file, "passphrase")
        text = case["text"] if "text" in case else canonical(case["signed"]) + "\n"
        assert agree(owner.page, owner.sign(case["object"]), text.removesuffix("\n"), keys[case["key"]]["public_key"])


def test_every_key_gets_a_passphrase_of_its_own(owner: Owner) -> None:
    """Which the page picks, and shows until the key is made: then the paper has to do."""
    page = owner.page
    seen = {owner.create(spare=spare)[1] for spare in ("no", "yes", "yes")}
    assert len(seen) == 3
    expect(page.locator("#new-passphrase")).to_be_hidden()
    expect(page.locator("#create")).to_be_hidden()
    expect(page.locator("#new-passphrase")).to_be_empty()
    # Another choice asks for another key as well.
    page.check('input[name="spare"][value="no"]')
    expect(page.locator("#create")).to_be_visible()
    expect(page.locator("#created")).to_be_empty()
    assert page.inner_text("#new-passphrase") not in {"", *seen}


def test_no_passphrase_gets_to_the_disk(browser_name: str, playwright: Playwright, tmp_path: Path) -> None:
    """Browsers write down what is in the fields of a page, to show it again after a crash."""
    if browser_name in ("firefox", "webkit"):
        pytest.skip("under Playwright it writes nothing down")
    profile = tmp_path / "profile"
    # The old headless mode writes nothing down either.
    options = {**installed(browser_name), "args": ["--headless=new"]}
    with playwright.chromium.launch_persistent_context(profile, **options) as context:
        page = context.new_page()
        page.goto(SIGN_PAGE.as_uri())
        owner = Owner(page, tmp_path)
        file, passphrase = owner.create()
        written = passphrase.upper().replace("-", " ")
        assert "打开了" in owner.open(file, written)
        public_key = page.input_value("#public-key")
        page.goto("about:blank")
        page.wait_for_timeout(4000)

    def found(text: str) -> list[Path]:
        forms = text.encode(), text.encode("utf-16-le")
        return [f for f in profile.rglob("*") if f.is_file() and any(form in f.read_bytes() for form in forms)]

    assert found(public_key), "the public key is in a field, so it is there"
    assert found(passphrase) + found(passphrase.replace("-", "")) + found(written) == []


def test_a_key_file_that_does_not_open(owner: Owner) -> None:
    owner.page.click("#open")
    expect(owner.page.locator("#opened")).to_have_text("先选密钥文件")
    file, passphrase = owner.create()
    wrong = "打不开：口令不对，或者密钥文件坏了"
    assert owner.open(file, passphrase[:-1]) == wrong
    changed = {**json.loads(file.read_text(encoding="utf-8")), "purpose": "server"}
    other = owner.folder / "other.json"
    other.write_text(json.dumps(changed))
    assert owner.open(other, passphrase) == wrong
    for text in ("", "[]", "{}", json.dumps(RELEASE), file.read_text()[:-1]):
        other.write_text(text)
        assert owner.open(other, passphrase) == "这不是密钥文件"
    # It has forgotten the key that was open before, and asks for one.
    owner.open(file, passphrase)
    owner.open(other, passphrase)
    owner.paste(json.dumps(RELEASE))
    owner.page.fill("#check-code", check_code(RELEASE))
    expect(owner.page.locator("#compared")).to_contain_text("对得上")
    expect(owner.page.locator("#sign")).to_be_disabled()
    owner.open(file, passphrase)
    expect(owner.page.locator("#sign")).to_be_enabled()


def test_a_key_signs_for_its_purpose_only(owner: Owner) -> None:
    owner.open(*owner.create("server"))
    owner.paste(json.dumps(RELEASE))
    owner.page.fill("#check-code", check_code(RELEASE))
    owner.page.click("#sign")
    expect(owner.page.locator("#outcome")).to_have_text(
        "要用签“安卓 App 的版本”的密钥，打开的是签“服务器的版本”的"
    )
    expect(owner.page.locator("#result")).to_be_hidden()


def test_only_what_somebody_else_has_looked_at(owner: Owner) -> None:
    page = owner.page
    owner.open(*owner.create())
    owner.paste(json.dumps(RELEASE))
    expect(page.locator("#sign")).to_be_disabled()
    expect(page.locator("#compared")).to_be_empty()

    page.fill("#check-code", check_code({**RELEASE, "sha256": "ac" * 32}))
    expect(page.locator("#compared")).to_have_text("对不上：要签的不是安全评审看过的那一份。先不要签，告诉项目里的线程。")
    expect(page.locator("#sign")).to_be_disabled()
    # The page does not say what it should be: the owner would copy it from here.
    assert check_code(RELEASE) not in page.inner_text("body")

    code = check_code(RELEASE).upper()
    page.fill("#check-code", f" {code[:32]} {code[32:]}\t")
    expect(page.locator("#sign")).to_be_enabled()
    owner.paste(json.dumps({**RELEASE, "size": 1}))
    expect(page.locator("#compared")).to_contain_text("对不上")
    expect(page.locator("#sign")).to_be_disabled()


def test_everything_that_is_signed_is_shown(owner: Owner) -> None:
    shown = owner.paste(json.dumps({**RELEASE, "min_sdk": 26, "surprise": {"<i>b</i>": [1, "二"]}}, ensure_ascii=False))
    assert shown.startswith("安卓 App 1.2.0（版本号 12）")
    for text in ("1.2.0", "https://usir.example/android/usir-1.2.0.apk", "ab" * 32, "52428800", "（1798000000000）"):
        assert text in shown
    # As text, not as HTML.
    assert "[zh-Hans]\n修好了<b>两处</b>错误\n更省电" in shown and 'surprise\t{"<i>b</i>":[1,"二"]}' in shown
    assert "最低的安卓系统，按 API 级别（min_sdk）\t26" in shown

    key = {"v": 1, "ctx": "usir:release-key-rotation:v1", "public_key": "A" * 43, "ts": 1798000000000}
    shown = owner.paste(json.dumps(key))
    assert "更换签安卓 App 的密钥" in shown and "说好要换密钥时才签" in shown and "A" * 43 in shown

    (manifest, _, change) = (case["object"] for case in vectors("server-release/manifest")["sign"])
    shown = owner.paste(json.dumps(manifest))
    assert shown.startswith("服务器第 7 版\n") and "安全更新" not in shown
    assert manifest["commit"] in shown and manifest["archive_sha256"] in shown and manifest["install_sha256"] in shown
    assert owner.paste(json.dumps({**manifest, "security": 7})).startswith("服务器第 7 版，安全更新\n")
    shown = owner.paste(json.dumps(change))
    assert "更换签服务器版本的密钥" in shown and "说好要换密钥时才签" in shown
    assert "\n".join(f'"{key}"' for key in change["keys"]) in shown


@pytest.mark.parametrize(
    ("text", "says"),
    [
        (json.dumps(RELEASE)[:-1], "可能没有整行复制"),
        (json.dumps(RELEASE)[1:], "第 4 个字起是多出来的"),
        (json.dumps(RELEASE).replace('"size"', '"url"'), "同一项写了两次：url"),
        (json.dumps({**RELEASE, "ctx": "usir:key-rotation:v1"}), "这个网页不签这一种内容"),
        (json.dumps({"ctx": "toString"}), "这个网页不签这一种内容"),
        (json.dumps({**RELEASE, "ctx": [RELEASE["ctx"]]}), "这个网页不签这一种内容"),
        (json.dumps({k: v for k, v in RELEASE.items() if k not in ("url", "sha256")}), "少了几项：安装包的地址、安装包的 SHA-256"),
        ("[]", "这不是能签名的内容"),
    ],
    ids=["cut-end", "cut-start", "twice", "other-purpose", "no-purpose", "purpose-in-a-list", "missing", "list"],
)
def test_what_it_does_not_sign(owner: Owner, text: str, says: str) -> None:
    owner.open(*owner.create())
    assert says in owner.paste(text)
    expect(owner.page.locator("#sign")).to_be_disabled()


def test_a_change_after_signing_takes_the_result_away(owner: Owner) -> None:
    owner.open(*owner.create())
    owner.sign(RELEASE)
    owner.paste(json.dumps({**RELEASE, "version_code": 13}))
    expect(owner.page.locator("#result")).to_be_hidden()


# ---- The page itself -----------------------------------------------------------------


def test_the_policy_names_this_script_and_these_styles() -> None:
    text = SIGN_PAGE.read_text(encoding="utf-8")
    for tag in ("script", "style"):
        (content,) = re.findall(rf"<{tag}>(.*?)</{tag}>", text, re.DOTALL)
        digest = base64.b64encode(hashlib.sha256(content.encode()).digest()).decode()
        assert f"{tag}-src 'sha256-{digest}'" in text, "sign.html: write this hash into the policy"


@pytest.fixture
def server() -> Iterator[tuple[str, list[str]]]:
    """The address of a server for the files next to the page, and what it was asked for."""
    asked: list[str] = []

    class Handler(http.server.SimpleHTTPRequestHandler):
        def log_message(self, format: str, *args: Any) -> None:
            asked.append(self.requestline)

        do_POST = http.server.SimpleHTTPRequestHandler.do_GET

    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Handler, directory=HERE)) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        yield f"http://127.0.0.1:{server.server_port}", asked
        server.shutdown()


def test_it_cannot_send_anything(browser: Browser, server: tuple[str, list[str]]) -> None:
    """Whatever a script on the page tries, short of leaving the page."""
    address, asked = server
    page = browser.new_page()
    page.goto(SIGN_PAGE.as_uri())
    page.evaluate(
        """async (address) => {
          const add = (tag, properties) => {
            const node = Object.assign(document.createElement(tag), properties);
            document.body.append(node);
            return node;
          };
          for (const attempt of [
            () => fetch(`${address}/fetch`, {mode: "no-cors"}),
            () => navigator.sendBeacon(`${address}/beacon`, "x"),
            () => add("img", {src: `${address}/image`}),
            () => add("iframe", {src: `${address}/frame`}),
            () => add("form", {action: `${address}/form`, method: "post"}).submit(),
          ]) {
            try { await attempt(); } catch { /* refused at once */ }
          }
        }""",
        address,
    )
    page.wait_for_timeout(500)
    assert asked == []
    page.close()


def test_it_does_nothing_when_it_comes_from_a_server(browser: Browser, server: tuple[str, list[str]]) -> None:
    address, asked = server
    page = browser.new_page()
    page.goto(f"{address}/sign.html")
    assert page.inner_text("body") == "请先把这个网页存到自己的电脑上，再打开存下来的文件。"
    assert asked[0] == "GET /sign.html HTTP/1.1"
    page.close()
