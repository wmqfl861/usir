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

    def crate(self, profile: str, name: str, unit: int, source: str, *endings: str) -> None:
        file = f"{name.replace('-', '_')}-{_unit(unit)}"
        self.file(f"{profile}/.fingerprint/{name}-{_unit(unit)}/invoked.timestamp")
        self.file(f"{profile}/deps/{file}.d", f"/t/deps/lib{file}.rmeta: {source}/src/lib.rs\n")
        for ending in endings or (".rlib", ".rmeta"):
            self.file(f"{profile}/deps/{'lib' if ending else ''}{file}{ending}")

    def script(self, profile: str, package: str, unit: int, version: str, made: int) -> None:
        directory = f"{profile}/build/{package}-{_unit(unit)}"
        program = f"build_script_build-{_unit(unit)}"
        self.file(f"{directory}/build-script-build", made=made)
        self.file(f"{directory}/{program}", made=made)
        source = f"/r/registry/src/{INDEX}/{package}-{version}/build.rs"
        self.file(f"{directory}/{program}.d", f"/t/{program}: {source}\n", made=made)
        self.file(f"{profile}/.fingerprint/{package}-{_unit(unit)}/invoked.timestamp")

    def run(self, profile: str, package: str, unit: int, made: int) -> None:
        directory = f"{profile}/build/{package}-{_unit(unit)}"
        self.file(f"{directory}/out/lib.a", made=made)
        self.file(f"{directory}/output", made=made)
        self.file(f"{profile}/.fingerprint/{package}-{_unit(unit)}/run-build-script.json")

    def units(self, profile: str, kind: str) -> list[str]:
        return sorted(path.name for path in (self.root / profile / kind).glob("*"))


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
    assert target.units(profile, ".fingerprint") == [
        f"serde-{_unit(1)}",
        f"sqlcipher-src-{_unit(3)}",
    ]
    assert target.units(profile, "deps") == [
        f"libserde-{_unit(1)}.rlib",
        f"libserde-{_unit(1)}.rmeta",
        f"libsqlcipher_src-{_unit(3)}.rlib",
        f"libsqlcipher_src-{_unit(3)}.rmeta",
        f"serde-{_unit(1)}.d",
        f"sqlcipher_src-{_unit(3)}.d",
    ]


def test_what_is_ours_goes(target: Target) -> None:
    ours = "/w/core/usir-matrix"
    target.crate("debug", "usir-matrix", 1, ours)
    # Of the tests in tests/, the programs and the .d files have the name of the test.
    target.crate("debug", "devserver", 2, ours, "")
    target.crate("debug", "syn", 3, f"/r/registry/src/{INDEX}/serde-1.0.228", ".so")
    target.file("debug/incremental/usir_matrix-1x2y3z/s-1/query-cache.bin")
    target.file("debug/examples/show")
    target.file("debug/libusir_ffi.so")
    target.file("debug/.cargo-lock")
    _prune(target)
    left = [str(p.relative_to(target.root)) for p in target.root.rglob("*") if p.is_file()]
    assert sorted(left) == [
        ".cached-units",
        "debug/.cargo-lock",
        f"debug/.fingerprint/syn-{_unit(3)}/invoked.timestamp",
        f"debug/deps/libsyn-{_unit(3)}.so",
        f"debug/deps/syn-{_unit(3)}.d",
    ]


def test_what_an_old_build_script_made_goes(target: Target) -> None:
    """Cargo compiles a build script before it runs it, and says nowhere which one it ran."""
    target.file("debug/deps/empty.d")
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
    kept = [f"openssl-sys-{_unit(n)}" for n in (3, 4, 5, 6)]
    assert target.units("debug", "build") == kept
    assert target.units("debug", ".fingerprint") == kept


def test_what_a_build_script_made_for_a_phone_stays(target: Target) -> None:
    """The scripts are programs for this machine and in another directory. Without what they
    made, cargo compiles all crates that need it once more."""
    phone = "aarch64-linux-android/debug"
    target.file("debug/deps/empty.d")
    target.file(f"{phone}/deps/empty.d")
    target.script("debug", "openssl-sys", 1, "0.9.111", made=1000)
    target.run(phone, "openssl-sys", 2, made=1010)
    target.script("debug", "openssl-sys", 3, "0.9.112", made=2000)
    target.run(phone, "openssl-sys", 4, made=2010)
    _prune(target)
    assert target.units("debug", "build") == [f"openssl-sys-{_unit(3)}"]
    assert target.units(phone, "build") == [f"openssl-sys-{_unit(4)}"]
    assert target.units(phone, ".fingerprint") == [f"openssl-sys-{_unit(4)}"]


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
    target.file(f"debug/.fingerprint/serde-{_unit(1)}/lib-serde", "fingerprint 1")
    assert compiled() == "compiled=true\n"
    # The next build starts from that cache. Our own crates are compiled each time.
    target.crate("debug", "usir-matrix", 2, "/w/core/usir-matrix")
    target.file(f"debug/.fingerprint/usir-matrix-{_unit(2)}/lib-usir_matrix", "fingerprint 2")
    target.file(f"debug/.fingerprint/serde-{_unit(1)}/invoked.timestamp", "later")
    assert compiled() == "compiled=false\n"
    # The same version with another feature is a unit of its own.
    target.crate("debug", "serde", 3, source)
    target.file(f"debug/.fingerprint/serde-{_unit(3)}/lib-serde", "fingerprint 3")
    assert compiled() == "compiled=true\n"
    assert compiled() == "compiled=false\n"
    # Compiled again in its old place, because something else has changed for it.
    target.file(f"debug/.fingerprint/serde-{_unit(1)}/lib-serde", "fingerprint 4")
    assert compiled() == "compiled=true\n"


def test_a_job_that_built_nothing_is_fine(target: Target, capsys: pytest.CaptureFixture) -> None:
    _prune(target)
    assert "nothing to prune" in capsys.readouterr().out
    assert not (target.root.parent / "output").exists(), "there is nothing to cache either"
    assert prune_cargo_target.main(["prune_cargo_target.py"]) == 2
