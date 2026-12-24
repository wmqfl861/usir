#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Check the dependency rules of the core library that cargo-deny cannot express.

    core_deps.py [--manifest-path core/Cargo.toml]

1. Only usir-matrix depends on matrix-sdk*, ruma* or vodozemac, so an SDK
   upgrade touches nothing else (C2).
2. The module crates depend on no other crate of the workspace but usir-types
   and the macro usir-async-trait; the real implementations are assembled only
   in usir-core (C2).
3. There is exactly one libsqlite3-sys, so the archive and the SDK's stores
   share one SQLCipher build (Cargo allows only one crate per `links` key).
4. webrtc is exactly the pinned version.
5. ring is not built for any target (`cargo tree -i ring --target all`).

Validation spikes under core/spikes/ are outside the workspace and not checked.
"""

from __future__ import annotations

import argparse
import json
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_MANIFEST = REPO_ROOT / "core" / "Cargo.toml"

MATRIX_CRATE = "usir-matrix"
MATRIX_PREFIXES = ("matrix-sdk", "ruma")
MATRIX_NAMES = {"vodozemac"}
# Modules: they may use only these crates of the workspace (dev-dependencies such
# as usir-testkit are fine).
MODULE_CRATES = {
    "usir-matrix",
    "usir-store",
    "usir-security",
    "usir-p2p",
    "usir-dm",
    "usir-community",
    "usir-platform",
    "usir-measure",
}
MODULE_ALLOWED = {"usir-types", "usir-async-trait"}
WEBRTC_VERSION = "0.21.4"


@dataclass(frozen=True)
class Dependency:
    crate: str
    name: str
    kind: str  # "normal", "dev" or "build"


def is_matrix_dependency(name: str) -> bool:
    return name.startswith(MATRIX_PREFIXES) or name in MATRIX_NAMES


def direct_dependencies(metadata: dict) -> list[Dependency]:
    """The direct dependencies of every workspace member."""
    members = set(metadata["workspace_members"])
    deps: list[Dependency] = []
    for package in metadata["packages"]:
        if package["id"] not in members:
            continue
        for dep in package["dependencies"]:
            deps.append(Dependency(package["name"], dep["name"], dep.get("kind") or "normal"))
    return deps


def check_metadata(metadata: dict) -> list[str]:
    """Rules 1 to 4 on the output of `cargo metadata --format-version 1`."""
    errors: list[str] = []
    workspace = {p["name"] for p in metadata["packages"] if p["id"] in set(metadata["workspace_members"])}

    for dep in direct_dependencies(metadata):
        if is_matrix_dependency(dep.name) and dep.crate != MATRIX_CRATE:
            errors.append(f"{dep.crate} depends on {dep.name}: only {MATRIX_CRATE} may use the Matrix SDK")
        if (
            dep.crate in MODULE_CRATES
            and dep.kind != "dev"
            and dep.name in workspace
            and dep.name not in MODULE_ALLOWED
        ):
            errors.append(
                f"{dep.crate} depends on {dep.name}: modules depend only on usir-types; "
                "assemble implementations in usir-core"
            )

    resolved = {node["id"] for node in metadata.get("resolve", {}).get("nodes", [])}
    versions: dict[str, set[str]] = {}
    for package in metadata["packages"]:
        if package["id"] in resolved:
            versions.setdefault(package["name"], set()).add(package["version"])

    sqlite = sorted(versions.get("libsqlite3-sys", set()))
    if len(sqlite) != 1:
        errors.append(f"expected exactly one libsqlite3-sys, found {sqlite or 'none'}")
    webrtc = sorted(versions.get("webrtc", set()))
    if webrtc and webrtc != [WEBRTC_VERSION]:
        errors.append(f"webrtc must be exactly {WEBRTC_VERSION}, found {webrtc}")
    return errors


def check_ring(tree_returncode: int, tree_stdout: str, tree_stderr: str) -> list[str]:
    """Rule 5 on the result of `cargo tree -i ring --target all`."""
    if tree_returncode != 0:
        if "did not match any packages" in tree_stderr:
            return []  # ring is not even in the lock file
        return [f"cargo tree failed: {tree_stderr.strip()}"]
    if tree_stdout.strip():
        return ["ring is built for some target:\n" + tree_stdout.rstrip()]
    return []


def run(args: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(args, capture_output=True, text=True, check=False)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--manifest-path", type=Path, default=DEFAULT_MANIFEST)
    args = parser.parse_args(argv)
    manifest = str(args.manifest_path)

    meta = run(["cargo", "metadata", "--format-version", "1", "--locked", "--manifest-path", manifest])
    if meta.returncode != 0:
        print(meta.stderr, file=sys.stderr)
        return 2
    errors = check_metadata(json.loads(meta.stdout))

    tree = run(["cargo", "tree", "--locked", "--manifest-path", manifest, "-i", "ring", "--target", "all",
                "-e", "normal,build,dev"])
    errors += check_ring(tree.returncode, tree.stdout, tree.stderr)

    for error in errors:
        print(f"error: {error}", file=sys.stderr)
    if not errors:
        print("core dependency rules: ok")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
