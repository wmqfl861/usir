# SPDX-License-Identifier: AGPL-3.0-only
"""Tests for tools/ci/prune_cargo_target.py: what stays in a cached target directory."""

import os
from pathlib import Path

import pytest

import prune_cargo_target

INDEX = "index.crates.io-1949cf8c6b5b557f"
LOCK = """version = 4

[[package]]
name = "openssl-sys"
version = "0.9.112"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "serde"
version = "1.0.228"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "sqlcipher-src"
version = "420.0.0+sqlcipher-4.20.0"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "usir-matrix"
version = "0.0.0"
"""


def _unit(number: int) -> str:
    return f"{number:016x}"


class Target:
    """A target directory as cargo leaves it, with empty files."""

    def __init__(self, root: Path) -> None:
        self.root = root

    def file(self, path: str, text: str = "", made: int = 1000) -> None:
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text, encoding="utf-8")
        os.utime(file, (made, made))

    def crate(self, profile: str, package: str, unit: int, source: str, *files: str) -> None:
        directory = f"{profile}/build/{package}/{_unit(unit)}"
        name = f"{package.replace('-', '_')}-{_unit(unit)}"
        self.file(f"{directory}/fingerprint/invoked.timestamp")
        self.file(f"{directory}/out/{name}.d", f"/t/lib{name}.rmeta: {source}/src/lib.rs\n")
        for file in files or (f"lib{name}.rlib", f"lib{name}.rmeta"):
            self.file(f"{directory}/out/{file}")

    def script(self, profile: str, package: str, unit: int, version: str, made: int) -> None:
        directory = f"{profile}/build/{package}/{_unit(unit)}"
        self.file(f"{directory}/fingerprint/invoked.timestamp")
        self.file(f"{directory}/out/build_script_build", made=made)
        source = f"/r/registry/src/{INDEX}/{package}-{version}/build.rs"
        self.file(f"{directory}/out/build_script_build.d", f"/t/build_script_build: {source}\n", made=made)

    def run(self, profile: str, package: str, unit: int, made: int) -> None:
        directory = f"{profile}/build/{package}/{_unit(unit)}"
        self.file(f"{directory}/fingerprint/run-build-script-build-script-build.json")
        self.file(f"{directory}/out/lib.a", made=made)
        self.file(f"{directory}/run/invoked.timestamp", made=made)

    def units(self, profile: str) -> list[str]:
        build = self.root / profile / "build"
        return sorted(f"{unit.parent.name} {int(unit.name, 16)}" for unit in build.glob("*/*"))


@pytest.fixture
def target(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Target:
    monkeypatch.setenv("CARGO_HOME", str(tmp_path / "cargo"))
    monkeypatch.setenv("GITHUB_OUTPUT", str(tmp_path / "output"))
    (tmp_path / "Cargo.lock").write_text(LOCK, encoding="utf-8")
    return Target(tmp_path / "target")


def _prune(target: Target) -> None:
    assert prune_cargo_target.main(["prune_cargo_target.py", str(target.root)]) == 0


@pytest.mark.parametrize("profile", ["debug", "aarch64-linux-android/release"])
def test_only_the_crates_of_the_lock_file_stay(target: Target, profile: str) -> None:
    source = f"/r/registry/src/{INDEX}"
    target.crate(profile, "serde", 1, f"{source}/serde-1.0.228")
    target.crate(profile, "serde", 2, f"{source}/serde-1.0.227")
    target.crate(profile, "sqlcipher-src", 3, f"{source}/sqlcipher-src-420.0.0+sqlcipher-4.20.0")
    target.crate(profile, "sqlcipher-src", 4, f"{source}/sqlcipher-src-419.0.6+sqlcipher-4.19.0")
    _prune(target)
    assert target.units(profile) == ["serde 1", "sqlcipher-src 3"]


def test_what_is_ours_goes(target: Target) -> None:
    ours = "/w/core/usir-matrix"
    target.crate("debug", "usir-matrix", 1, ours)
    target.crate("debug", "usir-matrix", 2, ours, f"devserver-{_unit(2)}")
    # Cargo has a directory for its documentation tests as well, which it compiles anew each time.
    target.file(f"debug/build/usir-matrix/{_unit(4)}/out/empty")
    target.crate("debug", "syn", 3, f"/r/registry/src/{INDEX}/serde-1.0.228", "libsyn.so")
    target.file("debug/incremental/usir_matrix-1x2y3z/s-1/query-cache.bin")
    target.file("debug/examples/show")
    target.file("debug/libusir_ffi.so")
    target.file("debug/.cargo-lock")
    _prune(target)
    left = [str(p.relative_to(target.root)) for p in target.root.rglob("*") if p.is_file()]
    assert sorted(left) == [
        ".cached-units",
        "debug/.cargo-lock",
        f"debug/build/syn/{_unit(3)}/fingerprint/invoked.timestamp",
        f"debug/build/syn/{_unit(3)}/out/libsyn.so",
        f"debug/build/syn/{_unit(3)}/out/syn-{_unit(3)}.d",
    ]
    assert not (target.root / "debug/build/usir-matrix").exists()


def test_what_an_old_build_script_made_goes(target: Target) -> None:
    """Cargo compiles a build script before it runs it, and says nowhere which one it ran."""
    target.script("debug", "openssl-sys", 1, "0.9.111", made=1000)
    target.run("debug", "openssl-sys", 2, made=1010)
    target.script("debug", "openssl-sys", 3, "0.9.112", made=2000)
    target.run("debug", "openssl-sys", 4, made=2010)
    # The same version once more, with other features.
    target.script("debug", "openssl-sys", 5, "0.9.112", made=3000)
    target.run("debug", "openssl-sys", 6, made=3010)
    # Nothing in use has this name any more.
    target.script("debug", "ring", 7, "0.17.14", made=4000)
    target.run("debug", "ring", 8, made=4010)
    _prune(target)
    assert target.units("debug") == [f"openssl-sys {n}" for n in (3, 4, 5, 6)]
    assert not (target.root / "debug/build/ring").exists()


def test_a_build_script_that_never_ran_goes(target: Target) -> None:
    target.script("debug", "openssl-sys", 1, "0.9.112", made=3000)
    (target.root / f"debug/build/openssl-sys/{_unit(2)}/run").mkdir(parents=True)
    _prune(target)
    assert target.units("debug") == ["openssl-sys 1"]


def test_what_a_build_script_made_for_a_phone_stays(target: Target) -> None:
    """The scripts are programs for this machine and in another directory. Without what they
    made, cargo compiles all crates that need it once more."""
    phone = "aarch64-linux-android/debug"
    target.script("debug", "openssl-sys", 1, "0.9.111", made=1000)
    target.run(phone, "openssl-sys", 2, made=1010)
    target.script("debug", "openssl-sys", 3, "0.9.112", made=2000)
    target.run(phone, "openssl-sys", 4, made=2010)
    _prune(target)
    assert target.units("debug") == ["openssl-sys 3"]
    assert target.units(phone) == ["openssl-sys 4"]


def test_downloads_of_other_versions_go(target: Target, tmp_path: Path) -> None:
    target.root.mkdir()
    cache = tmp_path / "cargo" / "registry" / "cache" / INDEX
    cache.mkdir(parents=True)
    for crate in ("serde-1.0.228", "serde-1.0.227", "sqlcipher-src-420.0.0+sqlcipher-4.20.0"):
        (cache / f"{crate}.crate").write_bytes(b"")
    _prune(target)
    assert sorted(path.name for path in cache.iterdir()) == [
        "serde-1.0.228.crate",
        "sqlcipher-src-420.0.0+sqlcipher-4.20.0.crate",
    ]


def test_a_build_that_compiled_a_crate_is_worth_a_cache(target: Target, tmp_path: Path) -> None:
    output = tmp_path / "output"

    def compiled() -> str:
        output.unlink(missing_ok=True)
        _prune(target)
        return output.read_text(encoding="utf-8")

    source = f"/r/registry/src/{INDEX}/serde-1.0.228"
    target.crate("debug", "serde", 1, source)
    target.file(f"debug/build/serde/{_unit(1)}/fingerprint/lib-serde", "fingerprint 1")
    assert compiled() == "compiled=true\n"
    # The next build starts from that cache. Our own crates are compiled each time.
    target.crate("debug", "usir-matrix", 2, "/w/core/usir-matrix")
    target.file(f"debug/build/usir-matrix/{_unit(2)}/fingerprint/lib-usir_matrix", "fingerprint 2")
    target.file(f"debug/build/serde/{_unit(1)}/fingerprint/invoked.timestamp", "later")
    assert compiled() == "compiled=false\n"
    # The same version with another feature is a unit of its own.
    target.crate("debug", "serde", 3, source)
    target.file(f"debug/build/serde/{_unit(3)}/fingerprint/lib-serde", "fingerprint 3")
    assert compiled() == "compiled=true\n"
    assert compiled() == "compiled=false\n"
    # Compiled again in its old place, because something else has changed for it.
    target.file(f"debug/build/serde/{_unit(1)}/fingerprint/lib-serde", "fingerprint 4")
    assert compiled() == "compiled=true\n"


def test_a_job_that_built_nothing_is_fine(target: Target, capsys: pytest.CaptureFixture) -> None:
    _prune(target)
    assert "nothing to prune" in capsys.readouterr().out
    assert not (target.root.parent / "output").exists(), "there is nothing to cache either"
    assert prune_cargo_target.main(["prune_cargo_target.py"]) == 2
