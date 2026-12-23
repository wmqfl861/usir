# SPDX-License-Identifier: AGPL-3.0-only
"""The images of the community directory and of the website, which install.sh builds from
the source it comes with. Each is named after that source and used again as long as it
stays the same.
"""

from __future__ import annotations

import re
import shutil
import subprocess
from pathlib import Path

import pytest

from tests.deploy.scripts import ROOT, bash, constants

#: Of each image: the Dockerfile, the directory that it is built from, and the setting of
#: install.sh that asks for it.
IMAGES = {
    "directory": ("server/directory/Dockerfile", ".", "DIRECTORY"),
    "site": ("web/site/Dockerfile", "web", "SITE"),
}


def sources(image: str) -> list[str]:
    """What an image is built from: what the .dockerignore lets in, and the two files that
    say how."""
    dockerfile, context, _ = IMAGES[image]
    ignore = (ROOT / f"{dockerfile}.dockerignore").read_text(encoding="utf-8").splitlines()
    lines = [line for line in ignore if line and not line.startswith("#")]
    # Nothing goes in but what is named.
    assert lines[0] == "*" and all(line.startswith("!") for line in lines[1:])
    named = [str(Path(context, line[1:])) for line in lines[1:]]
    return [dockerfile, f"{dockerfile}.dockerignore", *named]


def revision(image: str, root: Path) -> str:
    done = bash(
        "install.sh",
        ("fingerprint", f"{image}_revision"),
        f"{image}_revision",
        env={"root": str(root)},
    )
    assert done.returncode == 0, done.stderr
    return done.stdout.strip()


@pytest.mark.parametrize("image", IMAGES)
def test_an_image_is_named_after_all_it_is_built_from(tmp_path: Path, image: str) -> None:
    for name in sources(image):
        source, copy = ROOT / name, tmp_path / name
        copy.parent.mkdir(parents=True, exist_ok=True)
        if source.is_dir():
            shutil.copytree(source, copy)
        else:
            shutil.copy(source, copy)
    # The same source has the same name, wherever and whenever it was unpacked.
    seen = {revision(image, ROOT)}
    assert revision(image, tmp_path) in seen
    # What the build does not see does not count.
    own = tmp_path / Path(IMAGES[image][0]).parent
    for unseen in ("target", "node_modules"):
        (own / unseen).mkdir()
        (own / unseen / "x").write_text("x")
    (own / "README.md").write_text("x")
    assert revision(image, tmp_path) in seen
    for name in sources(image):
        changed = tmp_path / name
        if changed.is_dir():
            changed = changed / "new"
        with changed.open("a", encoding="utf-8") as file:
            file.write("\n")
        now = revision(image, tmp_path)
        assert re.fullmatch(r"[0-9a-f]{12}", now) and now not in seen, name
        seen.add(now)


@pytest.mark.parametrize("there", [True, False])
@pytest.mark.parametrize("image", IMAGES)
def test_an_image_is_built_once_for_each_source(image: str, there: bool) -> None:
    dockerfile, context, setting = IMAGES[image]
    done = bash(
        "install.sh",
        ("fingerprint", f"{image}_revision", f"build_{image}_image"),
        f"""
{constants("install.sh", "NO_DOWNLOAD")}
BUILD_PROXY=(--network host)
docker() {{
  echo "docker $*" >&2
  [ "$1" != image ] || {"true" if there else "false"}
}}
build_{image}_image
echo "${setting}_IMAGE"
""",
        env={"root": str(ROOT), f"{setting}_DOMAIN": "name.example.org", f"{setting}_IMAGE": ""},
    )
    assert done.returncode == 0, done.stderr
    name = done.stdout.splitlines()[-1]
    assert re.fullmatch(rf"usir-{image}:[0-9a-f]{{12}}", name)
    built = [line for line in done.stderr.splitlines() if line.startswith("docker build")]
    options = f"docker build --quiet --network host -f {ROOT}/{dockerfile} -t {name}"
    assert built == ([] if there else [f"{options} {ROOT / context}"])


def without_a_download(tmp_path: Path, image: str, *there: str) -> subprocess.CompletedProcess[str]:
    """The build of an image that cannot get what it needs, on a server that has these."""
    setting = IMAGES[image][2]
    (tmp_path / ".env").write_text(f"USIR_{setting}_IMAGE='usir-{image}:before'\n")
    return bash(
        "install.sh",
        ("fingerprint", f"{image}_revision", "stored", f"build_{image}_image"),
        f"""
{constants("install.sh", "NO_DOWNLOAD")}
BUILD_PROXY=()
docker() {{
  case "$1 ${{!#}}" in {"".join(f'"image {name}") ;; ' for name in there)}*) return 1 ;; esac
}}
build_{image}_image
echo "image=${setting}_IMAGE"
""",
        env={
            "root": str(ROOT),
            "HOME_DIR": str(tmp_path),
            f"{setting}_DOMAIN": "name.example.org",
            f"{setting}_IMAGE": "",
        },
    )


def test_no_server_waits_for_its_website(tmp_path: Path) -> None:
    """An upgrade that closes a hole does not fail for what npm or Docker Hub does not
    answer. The website is built by the version before, until the next run."""
    done = without_a_download(tmp_path, "site", "usir-site:before")
    assert (done.returncode, done.stdout.splitlines()[-1]) == (0, "image=usir-site:before")
    assert "注意：官网的镜像构建失败" in done.stderr and "以前那一版的" in done.stderr
    # Where that one is gone too, or there never was one, nothing builds the pages.
    done = without_a_download(tmp_path, "site")
    assert (done.returncode, done.stdout.splitlines()[-1]) == (0, "image=")
    assert "注意：官网的镜像构建失败" in done.stderr and "以前那一版的" not in done.stderr


def test_a_server_does_not_start_without_its_directory(tmp_path: Path) -> None:
    done = without_a_download(tmp_path, "directory", "usir-directory:before")
    assert done.returncode == 1 and "社群目录的镜像构建失败" in done.stderr
    assert "image=" not in done.stdout


@pytest.mark.parametrize("image", IMAGES)
def test_no_image_is_built_for_what_the_server_does_not_have(image: str) -> None:
    setting = IMAGES[image][2]
    done = bash(
        "install.sh",
        (f"build_{image}_image",),
        f'build_{image}_image\necho "image=${setting}_IMAGE"',
        env={f"{setting}_DOMAIN": "", f"{setting}_IMAGE": ""},
    )
    assert (done.returncode, done.stdout) == (0, "image=\n"), done.stderr


@pytest.mark.parametrize(("megabytes", "warned"), [(1900, True), (3700, True), (3900, False)])
def test_a_machine_too_small_to_compile_the_directory_is_told(megabytes: int, warned: bool) -> None:
    """Before it starts: a machine that runs out of memory stops its largest program, which
    can be the server that is still running."""
    done = bash(
        "install.sh",
        ("fingerprint", "directory_revision", "build_directory_image"),
        f"""
BUILD_PROXY=()
docker() {{ echo "docker $1" >&2; [ "$1" != image ]; }}
# Its size, instead of this machine's.
awk() {{ echo {megabytes}; }}
build_directory_image
""",
        env={"root": str(ROOT), "DIRECTORY_DOMAIN": "directory.example.org", "DIRECTORY_IMAGE": ""},
    )
    assert done.returncode == 0, done.stderr
    said = done.stderr.splitlines()
    warnings = [line for line in said if line.startswith("注意：")]
    assert (f"只有 {megabytes} MB 内存" in "".join(warnings)) is warned
    if warned:
        assert said.index(warnings[0]) < said.index("docker build")
