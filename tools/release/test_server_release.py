# SPDX-License-Identifier: AGPL-3.0-only
"""The packages of the server's releases and the way to a signed one, in a small repository
that is made here, with keys made from fixed seeds.

    pip install -r tools/requirements.txt
    python3 -m pytest -q tools/release/test_server_release.py
"""

from __future__ import annotations

import gzip
import hashlib
import io
import json
import os
import re
import shlex
import subprocess
import tarfile
from pathlib import Path
from typing import Any

import pytest
import server_package
import server_release
import trial_release
import usir_ref as ref
from server_release import ReleaseError
from wp1 import release_ref

SEEDS = {name: hashlib.sha256(f"test key {name}".encode()).digest() for name in ("a1", "a2", "b1", "b2", "x1")}
KEYS = {name: ref.b64url(ref.public_key(seed)) for name, seed in SEEDS.items()}

FILES = {
    "LICENSE": "The licence\n",
    "README.md": "not in the package\n",
    "server/deploy/install.sh": "#!/usr/bin/env bash\necho $Format:%H$\n",
    "server/deploy/compose.yaml": "services: {}\n",
    "server/deploy/dev/compose.yaml": "the development environment\n",
    "server/deploy/dev/synapse/baseline.yaml": "rc_message: 1\n",
    "server/synapse-modules/usir_synapse/__init__.py": "",
    "server/synapse-modules/usir_synapse/auth/texts/邮件.txt": "你好\n",
    "server/synapse-modules/usir_synapse_dev/__init__.py": "raise SystemExit\n",
    "web/admin/Dockerfile": "FROM scratch\n",
    "web/admin/test/app.test.tsx": "a test\n",
    "web/shared/constants.ts": "export {};\n",
    "web/site/index.html": "the website\n",
    server_package.LIST: """# The package.
LICENSE

server/deploy/
!server/deploy/dev/
server/deploy/dev/synapse/baseline.yaml
server/synapse-modules/usir_synapse/
web/admin/
!web/admin/test/
web/shared/
""",
    # What `git archive` would leave out, fill in and convert.
    ".gitattributes": "compose.yaml export-ignore\ninstall.sh export-subst\n*.ts text eol=crlf\n",
}


class Repo:
    """A repository like this one, and GitHub's side of it."""

    def __init__(self, folder: Path) -> None:
        self.root, self.pages = folder / "repo", folder / "pages"
        self.shown: dict[str, dict[str, Any]] = {}
        self.issues: list[dict[str, Any]] = []
        self.comments: list[tuple[int, str]] = []
        self.root.mkdir()
        self.minute = 0
        self.git("init", "-q", "-b", "main")
        for path, text in FILES.items():
            self.put(path, text)
        self.release(1)

    def git(self, *args: str) -> str:
        when = f"{1798000000 + 60 * self.minute} +0800"
        env = {**os.environ, "GIT_AUTHOR_DATE": when, "GIT_COMMITTER_DATE": when, "GIT_CONFIG_GLOBAL": os.devnull}
        who = ["-c", "user.name=Test", "-c", "user.email=test@usir.test"]
        return subprocess.run(["git", "-C", self.root, *who, *args], env=env, check=True, text=True, stdout=-1).stdout

    def put(self, path: str, text: str) -> None:
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8", newline="\n")
        if path.endswith(".sh"):
            file.chmod(0o755)

    def commit(self) -> str:
        self.minute += 1
        self.git("add", "-A")
        self.git("commit", "-q", "-m", "a change")
        return self.git("rev-parse", "HEAD").strip()

    def release(self, number: int, security: int = 0, keys: list[str] | None = None, decided: bool = True) -> str:
        about = {"v": 1, "release": number, "security": security, "date": "2027-01-10"}
        self.put(server_package.RELEASE_JSON, json.dumps(about))
        self.put(server_release.NOTES, "# 版本\n\n" + "".join(f"## 第 {n} 版（2027-01-10）\n\n- 改了 {n}\n\n" for n in range(number, 0, -1)) + "## 怎样加一版\n")
        constants: list[dict[str, Any]] = [{"name": "app_id", "value": "org.usir.app", "placeholder": not decided}]
        if keys:
            constants.append({"name": "server_release_keys", "value": [KEYS[key] for key in keys]})
        self.put(server_release.CONSTANTS, json.dumps({"version": 1, "constants": constants}))
        return self.commit()

    def gh(self, *args: str) -> str:
        """What publish and remind ask of GitHub."""
        given = dict(args[i + 1].split("=", 1) for i, arg in enumerate(args) if arg == "-f")
        if args[0] == "api" and args[1] == "--paginate":
            if "/releases?" in args[2]:
                return "".join(json.dumps(page) + "\n" for page in self.shown.values())
            states = {"open"} if "state=open" in args[2] else {"open", "closed"}
            assert args[2].startswith("repos/wmqfl861/usir/issues?labels=wp0&")
            listed = [issue for issue in self.issues if issue["state"] in states]
            return "".join(json.dumps({name: issue[name] for name in ("number", "title")}) + "\n" for issue in listed)
        if args[0] == "api":
            path = args[1].removeprefix("repos/wmqfl861/usir/issues")
            if path:
                self.comments.append((int(path.removeprefix("/").removesuffix("/comments")), given["body"]))
            else:
                self.issues.append({"number": 700 + len(self.issues), "state": "open", **given})
        elif args[1] == "create":
            tag, options = args[2], dict(zip(args[3::2], args[4::2], strict=False))
            self.shown[tag] = {"tag_name": tag, "draft": False, "prerelease": "--prerelease" in args}
            self.shown[tag]["of"] = options["--target"], options["--title"], Path(options["--notes-file"]).read_text()
            for file in map(Path, args[args.index("--prerelease") + 1 :]):
                page = self.pages / tag / file.name
                page.parent.mkdir(parents=True, exist_ok=True)
                page.write_bytes(file.read_bytes())
        else:
            assert args[1] == "edit" and "--prerelease=false" in args and "--latest=false" in args
            self.shown[args[2]]["prerelease"] = False
        return ""

    def publish(self) -> str:
        return server_release.publish(self.root)

    def check(self, number: int, change: str | None = None) -> dict[str, Any]:
        """What there is to sign, once the code for it is right."""
        said = server_release.check(self.root, number, "HEAD", change)
        line = said.splitlines()[-1]
        assert f"check code: {hashlib.sha256(line.encode()).hexdigest()}\n" in said
        return json.loads(line)

    def sign(self, manifest: dict[str, Any], key: str) -> str:
        """The file with the owner's signature, on main."""
        self.put(server_release.SIGNED, release_ref.write(manifest, SEEDS[key]))
        return self.commit()

    def verify(self) -> str:
        return server_release.verify(self.root, "HEAD")


@pytest.fixture
def repo(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Repo:
    repo = Repo(tmp_path)
    monkeypatch.setattr(server_release, "gh", repo.gh)
    monkeypatch.setattr(server_release, "DOWNLOADS", repo.pages.as_uri() + "/server-v{release}/")
    return repo


# ---- The package ---------------------------------------------------------------------


def test_the_same_bytes_whoever_packs_it(repo: Repo, tmp_path: Path) -> None:
    commit = repo.git("rev-parse", "HEAD").strip()
    digest = hashlib.sha256(server_package.pack(repo.root, commit)).hexdigest()
    # Written down here, because a package has to come out like this for as long as somebody
    # may want to look at an old one. A new Python or a change of the code that ends this
    # needs a way to pack the old releases.
    assert digest == "ca7bfc7041ac24c2b97d26970ad1cfd817bde37d7e99fa61bc11e3c2158f52d2"

    # Neither the settings of the machine nor what is not in the commit.
    repo.git("config", "core.autocrlf", "true")
    repo.git("config", "tar.umask", "0077")
    repo.put("server/deploy/compose.yaml", "changed, not committed\n")
    repo.put("server/deploy/new.sh", "not committed\n")
    env = {**os.environ, "TZ": "Asia/Shanghai", "LC_ALL": "C", "PYTHONUTF8": "0"}
    script = "import sys, pathlib, server_package as p; sys.stdout.buffer.write(p.pack(pathlib.Path(sys.argv[1]), sys.argv[2]))"
    again = subprocess.run(
        ["python3", "-c", script, repo.root, commit], cwd=Path(server_package.__file__).parent, env=env, check=True, stdout=-1
    )
    assert hashlib.sha256(again.stdout).hexdigest() == digest


def test_what_is_in_the_package(repo: Repo, tmp_path: Path) -> None:
    package, install = server_package.write(repo.root, "HEAD", tmp_path / "out")
    assert (package.name, install.name) == ("usir-server-1.tar.gz", "install.sh")
    assert install.read_text() == FILES["server/deploy/install.sh"]
    with tarfile.open(package) as tar:
        entries = tar.getmembers()
        texts = {entry.name: tar.extractfile(entry).read().decode() for entry in entries if entry.isfile()}  # type: ignore[union-attr]
    top = "usir-server-1/"
    inside = {name.removeprefix(top): text for name, text in texts.items()}
    assert set(inside) == {
        "LICENSE",
        "server/deploy/RELEASES.md",
        "server/deploy/compose.yaml",
        "server/deploy/dev/synapse/baseline.yaml",
        "server/deploy/install.sh",
        "server/synapse-modules/usir_synapse/__init__.py",
        "server/synapse-modules/usir_synapse/auth/texts/邮件.txt",
        "server/synapse-modules/usir_synapse/release.json",
        "web/admin/Dockerfile",
        "web/shared/constants.ts",
    }
    assert all(inside[path] == text for path, text in FILES.items() if path in inside)
    assert [entry.name for entry in entries] == sorted(entry.name for entry in entries)
    assert {(entry.uid, entry.gid, entry.uname, entry.gname, entry.mtime) for entry in entries} == {
        (0, 0, "root", "root", 1798000060)
    }
    modes = {entry.name: oct(entry.mode) for entry in entries}
    assert modes[top + "server/deploy/install.sh"] == "0o755" and modes[top + "LICENSE"] == "0o644"
    assert {modes[entry.name] for entry in entries if entry.isdir()} == {"0o755"}
    # Unpacking leaves every directory to an entry of its own.
    names = {entry.name for entry in entries}
    assert {str(Path(name).parent) for name in names} - {"."} <= names


@pytest.mark.parametrize("mode", ["120000", "160000"], ids=["link", "submodule"])
def test_only_files_can_be_in_it(repo: Repo, mode: str) -> None:
    blob = repo.git("rev-parse", "HEAD:LICENSE" if mode == "120000" else "HEAD").strip()
    repo.git("update-index", "--add", "--cacheinfo", f"{mode},{blob},server/deploy/other")
    repo.git("commit", "-q", "-m", "no file")
    with pytest.raises(server_package.PackageError, match="server/deploy/other: only files"):
        server_package.pack(repo.root, "HEAD")


@pytest.mark.parametrize("line", ["web/app/", "!web/admin/tests/", "web/shared"])
def test_the_list_names_only_what_is_there(repo: Repo, line: str) -> None:
    """A name that is wrong or has become wrong, and a directory that looks like a file."""
    repo.put(server_package.LIST, FILES[server_package.LIST] + line + "\n")
    repo.commit()
    with pytest.raises(server_package.PackageError, match=f"names what is not there: {line.removeprefix('!')}$"):
        server_package.pack(repo.root, "HEAD")


def test_the_package_has_what_install_sh_names() -> None:
    """In this repository. The server pipeline installs a server from the package as well."""
    root = server_package.REPO_ROOT
    paths = {path for path, *_ in server_package.contents(root, "HEAD")}
    script = server_package.read(root, "HEAD", server_package.INSTALL).decode()
    named = {f"server/deploy/{path}" for path in re.findall(r"\$here/(\w[\w./-]*)", script)}
    named |= set(re.findall(r"\$root/(\w[\w./-]*)", script))
    assert len(named) > 20
    # What the images are built from it says in the .dockerignore of each.
    commands = re.findall(r"docker build .*", script.replace("\\\n", " "))
    builds = [re.search(r'-f "\$root/([^"]+)" .*?"\$root/?([^"]*)" >', command) for command in commands if " -f " in command]
    assert len(builds) >= 2
    for dockerfile, context in (build.groups() for build in builds):  # type: ignore[union-attr]
        read_by_it = server_package.read(root, "HEAD", f"{dockerfile}.dockerignore").decode()
        named |= {f"{context}/{path}".lstrip("/") for path in re.findall(r"^!(.+)", read_by_it, re.MULTILINE)}
    missing = {name for name in named if name not in paths and not any(path.startswith(f"{name}/") for path in paths)}
    assert missing == set()
    assert not any("usir_synapse_dev" in path for path in paths)


# ---- To a signed release ---------------------------------------------------------------


def test_nothing_to_do_before_there_are_keys(repo: Repo) -> None:
    assert repo.publish().startswith("no server_release_keys")
    assert server_release.remind(repo.root) == "no release waits for a signature"
    assert repo.verify() == "no release is signed so far"
    assert repo.shown == {} and repo.issues == []


def test_from_a_new_number_to_a_signed_release(repo: Repo) -> None:
    commit = repo.release(2, security=2, keys=["a1", "a2"])
    repo.put("app/main.dart", "another change\n")
    repo.commit()
    assert repo.publish() == f"server-v2 is there, from {commit}\nrelease 2 waits for a signature"
    page = repo.shown["server-v2"]
    assert page["of"] == (commit, "服务器第 2 版", "- 改了 2\n") and page["prerelease"]
    (issue,) = repo.issues
    assert issue["title"] == "服务器第 2 版等签名" and issue["labels[]"] == "wp0"
    assert "当天签完" in issue["body"] and "server_release.py check 2`" in issue["body"]
    # Once is enough.
    assert repo.publish() == "nothing to do" and len(repo.issues) == 1

    manifest = repo.check(2)
    archive = (repo.pages / "server-v2" / "usir-server-2.tar.gz").read_bytes()
    assert manifest == {
        "archive_sha256": hashlib.sha256(archive).hexdigest(),
        "archive_size": len(archive),
        "commit": commit,
        "ctx": "usir:server-release:v1",
        "date": "2027-01-10",
        "install_sha256": hashlib.sha256(FILES["server/deploy/install.sh"].encode()).hexdigest(),
        "release": 2,
        "security": 2,
    }
    # As the owner's line arrives: without the newline, or with one too many.
    line = repo.root.parent / "line.txt"
    line.write_text("\n" + release_ref.write(manifest, SEEDS["a2"]) + "\n")
    assert server_release.accept(repo.root, line, "HEAD").startswith(f"release 2 is signed, and its package is what {commit}")
    assert (repo.root / server_release.SIGNED).read_text() == release_ref.write(manifest, SEEDS["a2"])
    repo.commit()
    assert repo.verify().startswith("release 2 is signed")
    assert repo.publish() == "server-v2 is signed, no longer a pre-release"
    assert repo.publish() == "nothing to do"

    later = repo.release(3, security=2, keys=["a1", "a2"])
    repo.publish()
    assert "当天签完" not in repo.issues[-1]["body"]
    said = server_release.check(repo.root, 3, "HEAD")
    assert said.startswith(f"release 3, 2027-01-10, no security update, commit {later}\n")
    (look,) = [line for line in said.splitlines() if "git diff" in line]
    assert look.startswith(f"    git diff {commit} {later} -- LICENSE ")
    assert {"server/deploy/", "tools/release/", "contracts/constants.yaml"} <= set(look.split())
    repo.sign(repo.check(3), "a1")
    assert repo.verify().startswith("release 3 is signed")
    with pytest.raises(ReleaseError, match="release 3 is signed already"):
        repo.check(2)


def test_values_that_are_not_decided_yet_are_named(waiting: Repo) -> None:
    assert "placeholder" not in server_release.check(waiting.root, 2, "HEAD")
    waiting.release(3, keys=["a1", "a2"], decided=False)
    waiting.publish()
    waiting.release(4, keys=["a1", "a2"])
    said = server_release.check(waiting.root, 3, "HEAD").splitlines()
    assert "not decided yet, still placeholders in contracts/constants.yaml: app_id" in said


def test_a_change_of_the_list_is_one_of_the_next_release(waiting: Repo) -> None:
    waiting.sign(waiting.check(2), "a1")
    # The website has been in the repository all along, and so have the tests.
    waiting.put(server_package.LIST, FILES[server_package.LIST].replace("!web/admin/test/\n", "") + "web/site/\n")
    waiting.commit()
    assert waiting.verify().startswith("release 2 is signed")

    waiting.release(3, keys=["a1", "a2"])
    waiting.publish()
    since, whole = (
        re.findall(r"^\+\+\+ b/(.*)", waiting.git(*shlex.split(line)[1:]), re.MULTILINE)
        for line in server_release.check(waiting.root, 3, "HEAD").splitlines()
        if "git diff" in line
    )
    assert server_package.LIST in since
    # A comparison with the release before does not show what did not change.
    assert whole == ["web/admin/test/app.test.tsx", "web/site/index.html"] and not {*since} & {*whole}


def test_a_run_that_stopped_halfway_is_made_up_for(repo: Repo, monkeypatch: pytest.MonkeyPatch) -> None:
    repo.release(2, security=2, keys=["a1", "a2"])

    def without_issues(*args: str) -> str:
        if args[:2] == ("api", "repos/wmqfl861/usir/issues"):
            raise ReleaseError("gh api: Bad Gateway")
        return repo.gh(*args)

    monkeypatch.setattr(server_release, "gh", without_issues)
    with pytest.raises(ReleaseError, match="Bad Gateway"):
        repo.publish()
    monkeypatch.setattr(server_release, "gh", repo.gh)
    assert repo.publish() == "release 2 waits for a signature"
    # An update that nobody signed goes on being one in the next release.
    repo.release(3, security=2, keys=["a1", "a2"])
    repo.publish()
    assert [issue["title"] for issue in repo.issues] == ["服务器第 2 版等签名", "服务器第 3 版等签名"]
    assert "当天签完" in repo.issues[-1]["body"]


def test_a_reminder_on_every_day_without_a_signature(waiting: Repo) -> None:
    added = int(waiting.git("show", "--no-patch", "--format=%ct"))
    day = 24 * 60 * 60
    server_release.remind(waiting.root, now=added + day - 1)
    assert waiting.comments == []
    said = server_release.remind(waiting.root, now=added + 2 * day + 5)
    assert said == "release 2 has waited for a signature for 2 days"
    ((number, comment),) = waiting.comments
    assert number == 700 and comment.startswith("第 2 版加进来 2 天了，还没有签。")

    waiting.sign(waiting.check(2), "a1")
    assert server_release.remind(waiting.root, now=added + 3 * day) == "no release waits for a signature"
    # Somebody closed the issue of the next one: that is an answer too.
    waiting.release(3, keys=["a1", "a2"])
    waiting.publish()
    waiting.issues[-1]["state"] = "closed"
    server_release.remind(waiting.root, now=added + 9 * day)
    assert len(waiting.comments) == 1 and waiting.publish() == "nothing to do"


def test_the_keys_come_with_a_release_that_knows_them(repo: Repo) -> None:
    repo.release(1, keys=["a1", "a2"])
    with pytest.raises(ReleaseError, match="release 1 was added before the keys"):
        repo.publish()


@pytest.fixture
def waiting(repo: Repo) -> Repo:
    """Release 2 is on GitHub and not signed."""
    repo.release(2, keys=["a1", "a2"])
    repo.publish()
    return repo


def repack(archive: bytes, change: str) -> bytes:
    """The same package with one byte of a file changed, one more file, or in another order."""
    out = io.BytesIO()
    with tarfile.open(fileobj=io.BytesIO(archive)) as old, tarfile.open(fileobj=out, mode="w", format=tarfile.USTAR_FORMAT) as new:
        entries = [(entry, old.extractfile(entry).read() if entry.isfile() else b"") for entry in old]  # type: ignore[union-attr]
        if change == "order":
            entries.reverse()
        if change == "more":
            more = tarfile.TarInfo("usir-server-2/zz")
            entries.append((more, b""))
        for entry, content in entries:
            if change == "content" and entry.name.endswith("compose.yaml"):
                content = content.replace(b"{}", b"[]")
            new.addfile(entry, io.BytesIO(content))
    return gzip.compress(out.getvalue(), mtime=0)


@pytest.mark.parametrize("change", ["content", "more", "order", "cut", "tail", "text", "install", "gone"])
def test_a_package_that_is_not_the_one_of_the_commit(waiting: Repo, change: str) -> None:
    page = waiting.pages / "server-v2"
    package = page / "usir-server-2.tar.gz"
    archive = package.read_bytes()
    match change:
        case "cut":
            package.write_bytes(archive[:-20])
        case "tail":
            package.write_bytes(archive + gzip.compress(b"\0" * 512))
        case "text":
            package.write_text("Not Found")
        case "install":
            (page / "install.sh").write_text("#!/bin/sh\n")
        case "gone":
            package.unlink()
        case _:
            package.write_bytes(repack(archive, change))
    with pytest.raises(ReleaseError):
        waiting.check(2)


def test_another_compression_is_the_same_package(waiting: Repo) -> None:
    package = waiting.pages / "server-v2" / "usir-server-2.tar.gz"
    package.write_bytes(gzip.compress(gzip.decompress(package.read_bytes()), compresslevel=1))
    assert waiting.check(2)["archive_sha256"] == hashlib.sha256(package.read_bytes()).hexdigest()


@pytest.mark.parametrize(
    ("changed", "says"),
    [
        ({"archive_size": 1}, "archive_size"),
        ({"date": "2027-01-11"}, "date"),
        ({"security": 1}, "security"),
        ({"more": 1, "date": "2027-01-11"}, "date, more"),
        ({"commit": "0" * 40}, "was added by"),
        ({"release": 1}, "was added by"),
        ({"release": 3}, "there is no release 3"),
    ],
    ids=lambda value: "-".join(value) if isinstance(value, dict) else "",
)
def test_a_manifest_that_says_something_else(waiting: Repo, changed: dict[str, Any], says: str) -> None:
    waiting.sign({**waiting.check(2), **changed}, "a1")
    with pytest.raises(ReleaseError, match=says):
        waiting.verify()


def test_a_manifest_that_somebody_else_signed(waiting: Repo) -> None:
    waiting.sign(waiting.check(2), "x1")
    with pytest.raises(ReleaseError, match="install.sh on main refuses the manifest: bad_signature"):
        waiting.verify()


def test_servers_never_go_back(waiting: Repo) -> None:
    second = waiting.check(2)
    waiting.release(3, keys=["a1", "a2"])
    waiting.publish()
    waiting.sign(waiting.check(3), "a1")
    waiting.sign(second, "a1")
    with pytest.raises(ReleaseError, match="release 3 was signed before"):
        waiting.verify()


# ---- A change of the keys ---------------------------------------------------------------


def test_a_change_of_the_keys(waiting: Repo) -> None:
    waiting.sign(waiting.check(2), "a1")
    said = server_release.new_keys(waiting.root, "HEAD", [KEYS["b1"], KEYS["b2"]])
    wanted = said.splitlines()[-1]
    assert f"check code: {hashlib.sha256(wanted.encode()).hexdigest()}\n" in said
    change = release_ref.write(json.loads(wanted), SEEDS["a2"])
    assert json.loads(change) == release_ref.change_keys([ref.public_key(SEEDS[k]) for k in ("b1", "b2")], SEEDS["a2"])

    with pytest.raises(ReleaseError, match="none of the keys that count now"):
        waiting.check(2, release_ref.write(json.loads(wanted), SEEDS["x1"]))
    manifest = waiting.check(2, change)
    assert manifest["next_keys"] == [json.loads(change)]
    # From now on only the new pair counts.
    waiting.sign(manifest, "a1")
    with pytest.raises(ReleaseError, match="install.sh on main refuses the manifest: bad_signature"):
        waiting.verify()
    waiting.sign(manifest, "b1")
    assert waiting.verify().startswith("release 2 is signed")

    # Every later release has it, also once new servers start from the new pair.
    waiting.release(3, keys=["b1", "b2"])
    assert waiting.verify().startswith("release 2 is signed")
    waiting.publish()
    third = waiting.check(3)
    assert third["next_keys"] == [json.loads(change)]
    waiting.sign({name: value for name, value in third.items() if name != "next_keys"}, "b2")
    with pytest.raises(ReleaseError, match="a server with release 2 refuses the manifest: bad_signature"):
        waiting.verify()
    # A file that no server took is put right by the next one.
    waiting.sign(third, "b2")
    assert waiting.verify().startswith("release 3 is signed")

    for keys in (["a1", "b1"], ["x1", "x1"], ["b1", "b2"]):
        with pytest.raises(ReleaseError, match="two public keys that have not been used"):
            server_release.new_keys(waiting.root, "HEAD~1", [KEYS[key] for key in keys])


def test_the_first_pair_is_not_just_replaced(waiting: Repo) -> None:
    """In constants.yaml: the servers that are installed know nothing of the new pair."""
    waiting.sign(waiting.check(2), "a1")
    waiting.release(3, keys=["b1", "b2"])
    with pytest.raises(ReleaseError, match="install.sh on main refuses the manifest: bad_signature"):
        waiting.verify()
    waiting.publish()
    waiting.sign(waiting.check(3), "b1")
    with pytest.raises(ReleaseError, match="a server with release 2 refuses the manifest: bad_signature"):
        waiting.verify()


# ---- For the tests of others -----------------------------------------------------------


@pytest.fixture
def checkout(tmp_path: Path) -> Path:
    """This repository as CI has it: only the newest commit, and no branch."""
    folder = tmp_path / "usir"
    here = server_package.REPO_ROOT
    server_package.git(here, "clone", "-q", "--depth", "1", "--no-tags", here.as_uri(), str(folder))
    install = folder / server_package.INSTALL
    script = install.read_text(encoding="utf-8")
    if not trial_release.KEYS_LINE.search(script):
        install.write_text(script.replace("\n", "\nRELEASE_KEYS=()\n", 1), encoding="utf-8")
        server_package.git(folder, *trial_release.AUTHOR, "commit", "-q", "-a", "-m", "with the line for the keys")
    server_package.git(folder, "checkout", "-q", "--detach")
    return folder


def test_a_trial_release_is_like_a_real_one(checkout: Path, tmp_path: Path) -> None:
    before = server_package.git(checkout, "rev-parse", "HEAD")
    private = trial_release.private_keys(tmp_path / "keys.json")
    now = server_package.release_at(checkout, "HEAD")["release"]
    for number, asked in ((now, None), (now + 1, now + 1)):
        folder = tmp_path / str(number)
        manifest = trial_release.trial(checkout, folder, private, asked, security=asked is not None)
        assert manifest["release"] == number and (manifest["security"] == number or asked is None)
        archive = folder / f"usir-server-{number}.tar.gz"
        assert {file.name for file in folder.iterdir()} == {"signed-release.json", archive.name, "install.sh"}
        assert manifest["archive_sha256"] == hashlib.sha256(archive.read_bytes()).hexdigest()
        assert manifest["install_sha256"] == hashlib.sha256((folder / "install.sh").read_bytes()).hexdigest()

        # Whoever trusts the keys that are in the package takes the manifest.
        with tarfile.open(archive) as tar:
            inside = {name: tar.extractfile(f"usir-server-{number}/{name}").read() for name in (  # type: ignore[union-attr]
                server_package.INSTALL,
                server_package.RELEASE_JSON,
                "server/synapse-modules/usir_synapse/common/constants.py",
            )}
        script, about, constants = inside.values()
        assert script == (folder / "install.sh").read_bytes() and json.loads(about)["release"] == number
        module: dict[str, Any] = {}
        exec(constants, module)
        keys = module["SERVER_RELEASE_KEYS"]
        assert f"\nRELEASE_KEYS=({' '.join(keys)})\n" in script.decode()
        text = (folder / "signed-release.json").read_text()
        assert release_ref.read(text, [ref.b64url_decode(key) for key in keys]) == manifest

    # The same keys again, and nothing has changed in the repository.
    assert trial_release.private_keys(tmp_path / "keys.json") == private and len({*private}) == 2
    assert server_package.git(checkout, "rev-parse", "HEAD") == before
    assert server_package.git(checkout, "status", "--porcelain") == b""


def test_a_trial_can_have_a_value_that_is_not_decided_yet(checkout: Path, tmp_path: Path) -> None:
    private = trial_release.private_keys(tmp_path / "keys.json")
    name = "official_server_name"
    trial_release.trial(checkout, tmp_path / "out", private, 90, decided={name: "example.org"})
    with tarfile.open(tmp_path / "out/usir-server-90.tar.gz") as tar:
        file = tar.extractfile("usir-server-90/web/shared/constants.ts")
        assert file is not None
        constants = file.read().decode()
    before, after = constants.split(f'\nexport const {name.upper()} = "example.org";\n')
    # This one is what it would be in a real release, and the others are what they were.
    assert "placeholder" not in before.rsplit("/**")[-1]
    source = (checkout / "web/shared/constants.ts").read_text(encoding="utf-8")
    was, others = source.split(f"\nexport const {name.upper()} = ")
    held = (was.rpartition("/**")[0] + others).count("A placeholder.")
    assert (before + after).count("A placeholder.") == held
    with pytest.raises(ReleaseError, match="has no official_name"):
        trial_release.trial(checkout, tmp_path / "none", private, decided={"official_name": "example.org"})


def test_a_trial_needs_the_line_for_the_keys(checkout: Path, tmp_path: Path) -> None:
    install = checkout / server_package.INSTALL
    install.write_text(trial_release.KEYS_LINE.sub("", install.read_text(encoding="utf-8")), encoding="utf-8")
    server_package.git(checkout, *trial_release.AUTHOR, "commit", "-q", "-a", "-m", "without the line")
    with pytest.raises(ReleaseError, match="has 0 lines"):
        trial_release.trial(checkout, tmp_path / "out", trial_release.private_keys(tmp_path / "keys.json"))
