# SPDX-License-Identifier: AGPL-3.0-only
from core_deps import check_metadata, check_ring


def package(name: str, version: str = "0.0.0", deps: list[tuple[str, str | None]] | None = None) -> dict:
    return {
        "id": f"{name}@{version}",
        "name": name,
        "version": version,
        "dependencies": [{"name": dep, "kind": kind} for dep, kind in (deps or [])],
    }


def metadata(packages: list[dict], members: list[str]) -> dict:
    return {
        "packages": packages,
        "workspace_members": [f"{m}@0.0.0" for m in members],
        "resolve": {"nodes": [{"id": p["id"]} for p in packages]},
    }


def good_packages() -> list[dict]:
    return [
        package("usir-types"),
        package("usir-matrix", deps=[("usir-types", None), ("matrix-sdk", None), ("usir-testkit", "dev")]),
        package("usir-store", deps=[("usir-types", None), ("rusqlite", None)]),
        package("usir-core", deps=[("usir-matrix", None), ("usir-store", None)]),
        package("usir-testkit", deps=[("usir-types", None)]),
        package("matrix-sdk", "0.20.0", deps=[("ruma", None), ("vodozemac", None)]),
        package("rusqlite", "0.41.1"),
        package("libsqlite3-sys", "0.39.1"),
        package("webrtc", "0.21.4"),
    ]


MEMBERS = ["usir-types", "usir-matrix", "usir-store", "usir-core", "usir-testkit"]


def test_good_graph_passes() -> None:
    assert check_metadata(metadata(good_packages(), MEMBERS)) == []


def test_only_usir_matrix_may_use_the_sdk() -> None:
    packages = good_packages() + [package("usir-dm", deps=[("ruma-common", None)])]
    errors = check_metadata(metadata(packages, MEMBERS + ["usir-dm"]))
    assert len(errors) == 1 and "usir-dm depends on ruma-common" in errors[0]


def test_sdk_deps_of_third_party_crates_are_fine() -> None:
    # matrix-sdk itself depends on ruma and vodozemac; it is not a member.
    assert check_metadata(metadata(good_packages(), MEMBERS)) == []


def test_modules_use_only_usir_types_and_the_macro() -> None:
    packages = good_packages() + [
        package("usir-p2p", deps=[("usir-types", None), ("usir-async-trait", None)]),
        package("usir-dm", deps=[("usir-p2p", None), ("usir-testkit", "dev")]),
        package("usir-media", deps=[("usir-store", None)]),
    ]
    packages.append(package("usir-async-trait"))
    members = MEMBERS + ["usir-p2p", "usir-dm", "usir-media", "usir-async-trait"]
    errors = sorted(check_metadata(metadata(packages, members)))
    assert len(errors) == 2
    assert "usir-dm depends on usir-p2p" in errors[0] and "usir-media depends on usir-store" in errors[1]


def test_exactly_one_libsqlite3_sys() -> None:
    packages = good_packages() + [package("libsqlite3-sys", "0.30.0")]
    errors = check_metadata(metadata(packages, MEMBERS))
    assert errors == ["expected exactly one libsqlite3-sys, found ['0.30.0', '0.39.1']"]


def test_webrtc_is_pinned() -> None:
    packages = [p for p in good_packages() if p["name"] != "webrtc"] + [package("webrtc", "0.22.0")]
    errors = check_metadata(metadata(packages, MEMBERS))
    assert errors == ["webrtc must be exactly 0.21.4, found ['0.22.0']"]


def test_unresolved_packages_do_not_count() -> None:
    meta = metadata(good_packages() + [package("libsqlite3-sys", "0.30.0")], MEMBERS)
    meta["resolve"]["nodes"] = [n for n in meta["resolve"]["nodes"] if n["id"] != "libsqlite3-sys@0.30.0"]
    assert check_metadata(meta) == []


def test_ring() -> None:
    assert check_ring(0, "", "warning: nothing to print.") == []
    assert check_ring(101, "", "error: package ID specification `ring` did not match any packages") == []
    assert check_ring(0, "ring v0.17.14\n└── rustls v0.23.49\n", "") != []
    assert check_ring(101, "", "error: failed to load manifest") != []
