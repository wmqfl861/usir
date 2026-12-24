# SPDX-License-Identifier: AGPL-3.0-only
"""The website on the official server (docs/adr/0025-official-website.md): what install.sh
writes for it with --site-domain, its place at the ingress proxy, and publish-site, which
builds the pages and puts them in place.

The pages and the rules by which they are served have their tests in web/site, which also
compare those rules with ingress/website.caddy. tests/e2e/wp1/two_servers.sh installs a
website and asks for its pages from outside. The image that the pages are built in is in
test_images.py, what of the website is in a backup in test_backup.py.
"""

from __future__ import annotations

import json
import os
import re
import shutil
import stat
import subprocess
import sys
from itertools import pairwise
from pathlib import Path
from typing import Any

import pytest
import yaml

from tests.deploy.scripts import BASH, DEPLOY, ROOT, bash, configure

DOMAIN = "hs1.example.org"
SITE = "www.example.org"
PUSH = "push.example.org"
DIRECTORY = "directory.example.org"
GOOGLE = "1234.apps.googleusercontent.com"
APPLE = "org.example.web"
COMPOSE = yaml.safe_load((DEPLOY / "compose.yaml").read_text(encoding="utf-8"))
RULES = (DEPLOY / "ingress/website.caddy").read_text(encoding="utf-8")
OWN_NAME = (DEPLOY / "ingress/site.caddy").read_text(encoding="utf-8")


def env(home: Path) -> dict[str, str]:
    lines = (home / ".env").read_text(encoding="utf-8")
    return dict(re.findall(r"^([A-Z_]+)='(.*)'$", lines, re.M))


def site(home: Path) -> str:
    return (home / "config/site.caddy").read_text(encoding="utf-8")


# -- the options -------------------------------------------------------------------------


def test_a_server_without_a_website_has_none_of_it(tmp_path: Path) -> None:
    done = configure(tmp_path)
    assert done.returncode == 0, done.stderr
    assert all(line.startswith("#") for line in site(tmp_path).splitlines())
    stored = env(tmp_path)
    assert stored["USIR_SITE_DOMAIN"] == stored["USIR_SITE_IMAGE"] == ""
    assert stored["USIR_SITE_HERE"] == "no"


def test_a_website_under_a_name_of_its_own(tmp_path: Path) -> None:
    clients = ("--google-client-ids", f"other,{GOOGLE}", "--apple-client-ids", APPLE)
    chosen = ("--site-google-client-id", GOOGLE, "--site-apple-client-id", APPLE)
    done = configure(tmp_path, "--site-domain", "WWW.example.org", *clients, *chosen)
    assert done.returncode == 0, done.stderr
    # How it is served, and the site that is served so.
    assert site(tmp_path) == f"{RULES}\n{OWN_NAME}"
    stored = env(tmp_path)
    assert (stored["USIR_SITE_DOMAIN"], stored["USIR_SITE_HERE"]) == (SITE, "elsewhere")
    assert stored["USIR_SITE_GOOGLE_CLIENT_ID"] == GOOGLE
    assert stored["USIR_SITE_APPLE_CLIENT_ID"] == APPLE
    assert re.fullmatch(r"usir-site:[0-9a-f]{12}", stored["USIR_SITE_IMAGE"])

    # The next run keeps it all.
    assert configure(tmp_path, "--push-domain", PUSH).returncode == 0
    now = env(tmp_path)
    assert {name: now[name] for name in stored if "_SITE_" in name} == {
        name: value for name, value in stored.items() if "_SITE_" in name
    }
    assert site(tmp_path) == f"{RULES}\n{OWN_NAME}"

    # An empty value takes it away, with what belongs to it.
    assert configure(tmp_path, "--site-domain", "").returncode == 0
    assert all(line.startswith("#") for line in site(tmp_path).splitlines())
    gone = {name: value for name, value in env(tmp_path).items() if "_SITE_" in name}
    assert gone.pop("USIR_SITE_HERE") == "no" and set(gone.values()) == {""}


def test_a_website_under_the_servers_name(tmp_path: Path) -> None:
    done = configure(tmp_path, "--site-domain", DOMAIN)
    assert done.returncode == 0, done.stderr
    # No second site of that name, which Caddy refuses: the Caddyfile's imports rest_yes.
    assert site(tmp_path) == RULES
    stored = env(tmp_path)
    assert (stored["USIR_SITE_DOMAIN"], stored["USIR_SITE_HERE"]) == (DOMAIN, "yes")


@pytest.mark.parametrize(
    ("named", "options"),
    [
        ("--site-domain", ("--site-domain", "www")),
        ("--site-domain", ("--site-domain", f"https://{SITE}")),
        ("--site-domain", ("--site-domain", f"{SITE}:8443")),
        ("--site-domain", ("--site-domain", "192.0.2.1")),
        ("--site-domain", ("--push-domain", PUSH, "--site-domain", PUSH)),
        ("--site-domain", ("--directory-domain", DIRECTORY, "--site-domain", DIRECTORY)),
        # This server takes no token that was made for another client.
        ("--site-google-client-id", ("--site-domain", SITE, "--site-google-client-id", GOOGLE)),
        ("--site-apple-client-id", ("--site-domain", SITE, "--site-apple-client-id", APPLE)),
        (
            "--site-google-client-id",
            ("--google-client-ids", "a,b", "--site-domain", SITE, "--site-google-client-id", "a,b"),
        ),
        (
            "--site-apple-client-id",
            ("--apple-client-ids", APPLE, "--site-domain", SITE, "--site-apple-client-id", "org"),
        ),
    ],
)
def test_wrong_values_stop_before_anything_is_written(
    tmp_path: Path, named: str, options: tuple[str, ...]
) -> None:
    done = configure(tmp_path, *options)
    assert done.returncode == 2, done.stdout + done.stderr
    assert named in done.stderr
    assert not list((tmp_path / "config").iterdir())


# -- its place at the ingress proxy ------------------------------------------------------


def test_the_ingress_proxy_reads_the_pages_and_nothing_else_of_the_website() -> None:
    ingress = COMPOSE["services"]["ingress"]
    mounts = [volume for volume in ingress["volumes"] if "site" in volume]
    # Not data/site, where publish-site works.
    assert mounts == [
        "./config/site.caddy:/etc/caddy/site.caddy:ro",
        "./data/site/www:/srv/site:ro",
    ]
    assert ingress["environment"]["USIR_SITE_DOMAIN"] == "${USIR_SITE_DOMAIN:-}"
    assert ingress["environment"]["USIR_SITE_HERE"] == "${USIR_SITE_HERE:-no}"
    assert re.findall(r"^\s*root \* (.+)$", RULES, re.M) == ["/srv/site/current"]
    caddyfile = (DEPLOY / "ingress/Caddyfile").read_text(encoding="utf-8")
    # Before the sites that use it.
    assert caddyfile.index("\nimport site.caddy\n") < caddyfile.index("\n{$USIR_DOMAIN} {\n")
    assert caddyfile.count("\timport rest_{$USIR_SITE_HERE:no}\n") == 1


def test_a_website_of_its_own_name_reaches_nothing_of_the_server() -> None:
    pages = RULES[: RULES.index("(rest_yes)")]
    for text in (pages, OWN_NAME):
        lines = [line.split("#")[0] for line in text.splitlines()]
        assert not re.search(r"reverse_proxy|forward_auth|import synapse|\blog\b", "\n".join(lines))
    own_site = OWN_NAME[: OWN_NAME.index("(rest_elsewhere)")]
    assert re.findall(r"^\s*import (.+)$", own_site, re.M) == [
        "to_https",
        "port443",
        "tls_{$USIR_TLS}",
        "website",
    ]


def test_the_servers_name_leads_to_a_website_elsewhere() -> None:
    rest = OWN_NAME[OWN_NAME.index("(rest_elsewhere) {") :]
    # The one address without a path, always to the same page; the rest is refused as before.
    assert [line.strip() for line in rest.splitlines()] == [
        "(rest_elsewhere) {",
        "handle / {",
        "redir https://{$USIR_SITE_DOMAIN}/ 302",
        "}",
        "import rest_no",
        "}",
    ]


def test_under_the_servers_name_it_gets_what_is_none_of_the_servers() -> None:
    rest = RULES[RULES.index("(rest_yes) {") :]
    assert rest.split() == ["(rest_yes)", "{", "handle", "{", "import", "website", "}", "}"]
    # What is the server's (test_deploy_files.py) comes first.
    caddyfile = (DEPLOY / "ingress/Caddyfile").read_text(encoding="utf-8")
    assert caddyfile.index("\thandle @served {\n") < caddyfile.index("\timport rest_{$")


# -- publish-site ------------------------------------------------------------------------

IMAGE = "usir-site:0123456789ab"
#: Of docker what publish-site needs: it has the one image; its texts are those in $OWN; a
#: build puts what is in $PAGES into its /out/site. Every call is a line of $CALLS.
DOCKER = f"""#!{sys.executable}
import json, os, shutil, subprocess, sys

args = sys.argv[1:]
with open(os.environ["CALLS"], "a", encoding="utf-8") as calls:
    calls.write(json.dumps(args) + "\\n")
if args[:2] == ["image", "inspect"]:
    sys.exit(args[2] != "{IMAGE}")
if "--entrypoint" in args:
    assert args[args.index("--entrypoint") + 1 :][:5] == ["tar", "{IMAGE}", "-C", "content", "-c"]
    sys.exit(subprocess.call(["tar", "-C", os.environ["OWN"], "-c", "."]))
mounts = [args[i + 1].split(":") for i, arg in enumerate(args) if arg == "-v"]
(out,) = [source for source, target, *_ in mounts if target == "/out"]
shutil.copytree(os.environ["PAGES"], out + "/site", symlinks=True)
if os.environ.get("FAILS"):
    sys.exit("content/zh/rules.md:3: no")
"""
PAGES = {
    "index.html": "home",
    "en/index.html": "home in English",
    "404.html": "not found",
    "download.html": "download",
    ".well-known/assetlinks.json": "[]",
}


def write(directory: Path, files: dict[str, str]) -> None:
    for name, content in files.items():
        file = directory / name
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(content, encoding="utf-8")


def read(directory: Path) -> dict[str, str]:
    return {
        str(file.relative_to(directory)): file.read_text(encoding="utf-8")
        for file in directory.rglob("*")
        if file.is_file()
    }


class Website:
    """An installed server with a website, as far as publish-site sees it."""

    def __init__(self, path: Path, **settings: str) -> None:
        self.home, self.pages, self.own = path / "usir", path / "pages", path / "own"
        self.calls = path / "calls"
        self.bin = path / "bin"
        self.site = self.home / "data/site"
        self.www, self.given = self.site / "www", self.site / "given"
        (self.home / "bin").mkdir(parents=True)
        self.www.mkdir(parents=True)
        shutil.copy(DEPLOY / "publish-site.sh", self.home / "bin/publish-site")
        stored = {
            "USIR_DOMAIN": DOMAIN,
            "USIR_SITE_DOMAIN": SITE,
            "USIR_SITE_GOOGLE_CLIENT_ID": GOOGLE,
            "USIR_SITE_APPLE_CLIENT_ID": "",
            "USIR_SITE_IMAGE": IMAGE,
            **settings,
        }
        (self.home / ".env").write_text("".join(f"{k}='{v}'\n" for k, v in stored.items()))
        write(self.pages, PAGES)
        names = [f"{language}/{name}" for language in ("zh", "en") for name in ("home", "rules")]
        write(self.own, {f"{name}.md": f"# {name}\n" for name in names})
        # Root's work without root: nothing changes its owner.
        programs = {"docker": DOCKER, "id": "#!/bin/sh\necho 0\n", "chown": "#!/bin/sh\n"}
        write(self.bin, programs)
        for name in programs:
            (self.bin / name).chmod(0o755)

    def publish(self, *options: str, **environment: str) -> subprocess.CompletedProcess[str]:
        assert BASH is not None
        self.calls.write_text("")
        return subprocess.run(  # noqa: S603 - our script with test values
            [BASH, str(self.home / "bin/publish-site"), *options],
            capture_output=True,
            text=True,
            env={
                "PATH": f"{self.bin}{os.pathsep}{os.environ['PATH']}",
                "CALLS": str(self.calls),
                "OWN": str(self.own),
                "PAGES": str(self.pages),
                **environment,
            },
            check=False,
        )

    def published(self, *options: str) -> str:
        done = self.publish(*options)
        assert done.returncode == 0, done.stderr
        # Nothing of the work is left.
        assert {file.name for file in self.site.iterdir()} == {"www", "given", ".lock"}
        return done.stdout

    @property
    def current(self) -> str:
        return os.readlink(self.www / "current")

    def build(self) -> list[str]:
        """The options that the build's container got in the last run, one string each."""
        *_, args = [json.loads(line) for line in self.calls.read_text().splitlines()]
        assert args[:2] == ["run", "--rm"] and args[-1] == IMAGE
        return [f"{name} {value}" for name, value in pairwise(args)]

    def environment(self) -> dict[str, str]:
        given = [option[3:] for option in self.build() if option.startswith("-e ")]
        return dict(setting.split("=", 1) for setting in given)

    def mounts(self) -> dict[str, str]:
        """Where what the build can read is on this machine, by its place in the container;
        of what is kept, the name in given/."""
        found = {}
        for option in self.build():
            if option.startswith("-v ") and not option.endswith(":/out"):
                source, target, mode = option[3:].split(":")
                assert mode == "ro"
                found[target] = source.partition("/given/")[2]
        return found


@pytest.fixture
def website(tmp_path: Path) -> Website:
    return Website(tmp_path)


def test_the_pages_are_put_in_place_and_replaced_as_a_whole(website: Website) -> None:
    said = website.published()
    assert f"官网更新了：https://{SITE}/" in said
    first = website.current
    assert read(website.www / first) == PAGES
    # For the ingress proxy, which is not root.
    for file in (website.www / first).rglob("*"):
        assert stat.S_IMODE(file.stat().st_mode) == (0o755 if file.is_dir() else 0o644)

    # The same again is no change.
    assert "官网没有变化" in website.published()
    assert website.current == first

    write(website.pages, {"index.html": "new", "en/index.html": "new", "u.html": "new"})
    (website.pages / "download.html").unlink()
    said = website.published()
    second = website.current
    assert second != first and read(website.www / second) == read(website.pages)
    assert "变了的地址：/ /download /en/ /u\n" in said
    # A reader of a page may still want what belongs to it.
    assert {file.name for file in website.www.iterdir()} == {"current", first, second}

    write(website.pages, {"index.html": "newer"})
    website.published()
    assert {file.name for file in website.www.iterdir()} == {"current", second, website.current}


def test_the_build_gets_nothing_but_what_it_needs(website: Website) -> None:
    website.published()
    options = website.build()
    assert {
        "--network none",
        "--cap-drop ALL",
        "--memory 1g",
        "--security-opt no-new-privileges:true",
        "--user 65534:65534",
    } <= set(options)
    assert any(option.startswith("--read-only ") for option in options)
    assert website.mounts() == {}
    assert website.environment() == {
        "USIR_SITE_SERVER_NAME": DOMAIN,
        "USIR_SITE_GOOGLE_CLIENT_ID": GOOGLE,
        "USIR_SITE_APPLE_CLIENT_ID": "",
        "USIR_SITE_APP_STORE_ID": "",
        "USIR_SITE_GOOGLE_PLAY": "",
    }


def test_the_build_gets_the_signed_release_that_is_installed(website: Website) -> None:
    """For what the guide for other servers says about install.sh."""
    signed = website.home / "signed-release.json"
    signed.write_text("{}\n")
    website.published()
    assert f"-v {signed}:/release.json:ro" in website.build()
    assert website.environment()["USIR_SITE_SERVER_RELEASE"] == "/release.json"
    # What is installed next may have come without a signature.
    signed.unlink()
    website.published()
    assert website.mounts() == {}
    assert "USIR_SITE_SERVER_RELEASE" not in website.environment()


def test_the_build_knows_what_it_is_told() -> None:
    script = (DEPLOY / "publish-site.sh").read_text(encoding="utf-8")
    told = set(re.findall(r'-e "?(USIR_SITE_[A-Z_]+)=', script))
    config = (ROOT / "web/site/tools/config.ts").read_text(encoding="utf-8")
    known = set(re.findall(r"\bUSIR_SITE_[A-Z_]+", config))
    assert len(told) == 8 and told <= known


def test_what_is_given_stays_until_it_is_taken_away(website: Website, tmp_path: Path) -> None:
    write(tmp_path / "new", {"release.json": "{}", "usir-1.0.0.apk": "apk"})
    release, package = tmp_path / "new/release.json", tmp_path / "new/usir-1.0.0.apk"
    android = ("--android-release", str(release), "--android-package", str(package))
    website.published(*android, "--app-store-id", "1234567890", "--google-play", "yes")
    release.unlink()

    def told() -> tuple[dict[str, str], str, str]:
        environment = website.environment()
        names = ("USIR_SITE_APP_STORE_ID", "USIR_SITE_GOOGLE_PLAY")
        return website.mounts(), *(environment[name] for name in names)

    given = {"/given": "android"}
    assert told() == (given, "1234567890", "yes")
    files = {
        "USIR_SITE_ANDROID_RELEASE": "release.json",
        "USIR_SITE_ANDROID_PACKAGE": "package.apk",
    }
    for _ in range(2):
        environment = website.environment()
        assert {name: environment[name] for name in files} == {
            name: f"/given/{file}" for name, file in files.items()
        }
        assert read(website.given / "android") == {"release.json": "{}", "package.apk": "apk"}
        # By a run without options, an upgrade say.
        website.published()
    assert told() == (given, "1234567890", "yes")

    website.published("--google-play", "no")
    assert told() == (given, "1234567890", "")
    website.published("--android-release", "", "--android-package", "")
    assert told() == ({}, "1234567890", "")
    assert not (website.given / "android").exists()
    website.published("--app-store-id", "")
    assert told() == ({}, "", "")


def test_of_the_texts_only_those_that_differ_are_kept(website: Website, tmp_path: Path) -> None:
    mine = tmp_path / "mine"
    # A whole copy of web/site/content, say, with one text changed.
    write(mine, {**read(website.own), "zh/rules.md": "# mine\n", "zh/self-host.md": "# mine\n"})
    said = website.published("--text", str(mine))
    assert "这些文字是用 --text 给的，和这一版自带的不同：zh/rules.md\n" in said
    assert website.mounts() == {"/src/site/content/zh/rules.md": "text/zh/rules.md"}
    assert read(website.given / "text") == {"zh/rules.md": "# mine\n"}

    # An upgrade to a version that has it: from then on what the versions say shows.
    write(website.own, {"zh/rules.md": "# mine\n"})
    assert "--text" not in website.published()
    assert website.mounts() == {} and not (website.given / "text").exists()
    write(website.own, {"zh/rules.md": "# newer\n"})
    website.published()
    assert website.mounts() == {}

    website.published("--text", str(mine))
    assert website.mounts() != {}
    website.published("--text", "")
    assert website.mounts() == {} and not (website.given / "text").exists()


def test_the_facts_are_kept_apart_from_the_texts(website: Website, tmp_path: Path) -> None:
    """The texts change with every version, who runs the server does not."""
    place = "/src/site/content/facts.json"
    facts, mine = tmp_path / "facts.json", tmp_path / "mine"
    facts.write_text('{"mail": "a@example.org"}\n', encoding="utf-8")
    write(mine, {"facts.json": "{}\n", "zh/rules.md": "# mine\n", "en/rules.md": "# mine\n"})
    website.published("--facts", str(facts))
    facts.unlink()
    assert website.mounts() == {place: "facts.json"}

    # Those next to the texts are the repository's, which knows none.
    website.published("--text", str(mine))
    texts = {f"/src/site/content/{name}/rules.md": f"text/{name}/rules.md" for name in ("zh", "en")}
    assert website.mounts() == {place: "facts.json", **texts}
    assert read(website.given / "text") == {"zh/rules.md": "# mine\n", "en/rules.md": "# mine\n"}
    website.published("--text", "")
    assert website.mounts() == {place: "facts.json"}
    assert (website.given / "facts.json").read_text() == '{"mail": "a@example.org"}\n'

    website.published("--facts", "")
    assert website.mounts() == {} and not (website.given / "facts.json").exists()


def test_the_facts_are_where_the_build_reads_them() -> None:
    pages = (ROOT / "web/site/tools/pages.ts").read_text(encoding="utf-8")
    assert 'FACTS_FILE = "facts.json"' in pages
    assert (ROOT / "web/site/content/facts.json").is_file()


def test_the_pages_that_are_still_drafts_are_named(website: Website) -> None:
    mark = '<p class="draft">'
    assert mark in (ROOT / "web/site/tools/pages.ts").read_text(encoding="utf-8")
    assert "草稿" not in website.published()
    write(website.pages, {"rules.html": mark, "en/rules.html": mark, "u.html": "none"})
    # Also when nothing has changed.
    for _ in range(2):
        said = website.published()
        assert "注明是草稿的：/en/rules /rules\n" in said and "--facts" in said
    write(website.pages, {"rules.html": "done", "en/rules.html": "done"})
    assert "草稿" not in website.published()


def test_every_text_can_be_given_but_the_guide_for_other_servers() -> None:
    script = (DEPLOY / "publish-site.sh").read_text(encoding="utf-8")
    line = re.search(r'^TEXTS="(.*)"$', script, re.M)
    assert line is not None
    for language in ("zh", "en"):
        there = {file.stem for file in (ROOT / "web/site/content" / language).glob("*.md")}
        assert there == {*line.group(1).split(), "self-host"}


@pytest.mark.parametrize(
    "problem", ["the build fails", "a link", "not whole", "no such file", "a full disk"]
)
def test_nothing_changes_when_something_is_wrong(
    website: Website, tmp_path: Path, problem: str
) -> None:
    website.published("--app-store-id", "1", "--google-play", "yes")
    before = website.current, read(website.site)
    options: tuple[str, ...] = ("--app-store-id", "2")
    environment = {}
    write(website.pages, {"index.html": "new"})
    if problem == "the build fails":
        environment["FAILS"] = "1"
    elif problem == "a link":
        (website.pages / "keys.html").symlink_to("/data/caddy")
    elif problem == "not whole":
        (website.pages / "404.html").unlink()
    elif problem == "a full disk":
        disk = (
            "Filesystem 1M-blocks Used Available Use% Mounted on\n/dev/sda1 20000 19000 900 96% /"
        )
        write(website.bin, {"df": f"#!/bin/sh\ncat <<EOF\n{disk}\nEOF\n"})
        (website.bin / "df").chmod(0o755)
    else:
        options += ("--text", str(tmp_path / "none"))
    done = website.publish(*options, **environment)
    assert done.returncode == 1 and "官网更新了" not in done.stdout
    if problem == "the build fails":
        # What is wrong, from the build itself.
        assert "content/zh/rules.md:3: no\n错误：官网没有构建成" in done.stderr
    assert (website.current, read(website.site)) == before
    assert {file.name for file in website.site.iterdir()} == {"www", "given", ".lock"}


@pytest.mark.parametrize(
    ("options", "named"),
    [
        (("--android-release", "a.json"), "--android-package"),
        (("--android-release", "a.json", "--android-package", ""), "--android-package"),
        (("--app-store-id", "id1234567890"), "--app-store-id"),
        (("--google-play", "maybe"), "--google-play"),
        (("--text",), "--text"),
        (("--facts",), "--facts"),
        (("--server", DOMAIN), "--server"),
    ],
)
def test_options_that_make_no_sense(website: Website, options: tuple[str, ...], named: str) -> None:
    done = website.publish(*options)
    assert done.returncode == 2 and named in done.stderr.splitlines()[-1]
    assert website.calls.read_text() == "" and not (website.www / "current").exists()


def test_a_text_is_given_in_both_languages(website: Website, tmp_path: Path) -> None:
    write(tmp_path / "mine", {"zh/rules.md": "# mine\n"})
    done = website.publish("--text", str(tmp_path / "mine"))
    assert done.returncode == 1 and "en/rules.md" in done.stderr
    # Nor is a directory without any the version's own texts.
    (tmp_path / "empty").mkdir()
    done = website.publish("--text", str(tmp_path / "empty"))
    assert done.returncode == 1 and "没有官网的文字" in done.stderr


def test_a_server_without_a_website_and_one_without_the_image(tmp_path: Path) -> None:
    without = Website(tmp_path / "a", USIR_SITE_DOMAIN="", USIR_SITE_IMAGE="").publish()
    assert without.returncode == 2 and "usir-admin upgrade --site-domain" in without.stderr
    for image in ("usir-site:ffffffffffff", ""):
        other = Website(tmp_path / f"b{image[-1:]}", USIR_SITE_IMAGE=image).publish()
        assert other.returncode == 1 and "usir-admin upgrade" in other.stderr


def test_the_next_run_cleans_up_after_one_that_was_cut_off(website: Website) -> None:
    website.published("--app-store-id", "1234567890")
    # Cut off between taking away what was given before and putting the new in its place.
    website.given.rename(website.site / "given.old")
    write(website.site, {".stage.AbCdEf/given/settings": "APP_STORE_ID='1'\n"})
    website.published()
    assert website.environment()["USIR_SITE_APP_STORE_ID"] == "1234567890"


# -- its part in an installation ---------------------------------------------------------


def publish_site(home: Path, domain: str, script: str = "exit 0", image: str = IMAGE) -> Any:
    write(home, {"bin/publish-site": f"#!/bin/sh\n{script}\n"})
    (home / "bin/publish-site").chmod(0o755)
    return bash(
        "install.sh",
        ("publish_site",),
        "publish_site\necho on",
        env={"HOME_DIR": str(home), "SITE_DOMAIN": domain, "SITE_IMAGE": image},
    )


def test_pages_that_cannot_be_built_do_not_stop_the_server(tmp_path: Path) -> None:
    done = publish_site(tmp_path, SITE, "echo 'rules.md:3: no' >&2; exit 1")
    assert (done.returncode, done.stdout) == (0, "on\n")
    assert done.stderr.startswith("rules.md:3: no\n注意：官网的页面没有换成新的")
    # Without the image it is not even tried: what it lacks has been said.
    done = publish_site(tmp_path, SITE, "echo must not run; exit 1", image="")
    assert (done.returncode, done.stdout, done.stderr) == (0, "on\n", "")


def test_without_the_option_the_pages_go_and_what_was_given_stays(tmp_path: Path) -> None:
    write(tmp_path / "data/site", {"www/1/index.html": "x", "given/settings": "x"})
    (tmp_path / "data/site/www/current").symlink_to("1")
    done = publish_site(tmp_path, "", "echo must not run; exit 1")
    assert (done.returncode, done.stdout) == (0, "on\n"), done.stderr
    # The directory itself is what the ingress proxy has.
    assert (tmp_path / "data/site/www").is_dir()
    assert read(tmp_path / "data/site") == {"given/settings": "x"}


def summary(domain: str = SITE, **settings: str) -> str:
    done = bash(
        "install.sh",
        ("built_in", "site_summary"),
        "site_summary",
        env={
            "root": str(ROOT),
            "HOME_DIR": "/opt/usir",
            "SITE_DOMAIN": domain,
            "GOOGLE_CLIENT_IDS": "",
            "APPLE_CLIENT_IDS": "",
            "SITE_GOOGLE_CLIENT_ID": "",
            "SITE_APPLE_CLIENT_ID": "",
            **settings,
        },
    )
    assert done.returncode == 0, done.stderr
    return done.stdout


def test_the_closing_notes_say_what_the_website_lacks() -> None:
    # The app's links lead to the name that is built into it.
    constants = yaml.safe_load((ROOT / "contracts/constants.yaml").read_text(encoding="utf-8"))
    (built_in,) = (
        entry["value"] for entry in constants["constants"] if entry["name"] == "website_domain"
    )
    assert f"App 里写的官网是 {built_in}" in summary()
    here = summary(built_in)
    assert here.count("\n") == 1 and f"https://{built_in}/" in here
    # Who signed up with these can delete the account only in the app.
    both = {"GOOGLE_CLIENT_IDS": GOOGLE, "APPLE_CLIENT_IDS": APPLE}
    assert "用 Google、Apple 注册的人" in summary(built_in, **both)
    assert "用 Apple 注册的人" in summary(built_in, **both, SITE_GOOGLE_CLIENT_ID=GOOGLE)
    assert (
        summary(built_in, **both, SITE_GOOGLE_CLIENT_ID=GOOGLE, SITE_APPLE_CLIENT_ID=APPLE) == here
    )
