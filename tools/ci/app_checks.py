#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Checks of the Flutter app (app/) that need no Flutter.

    app_checks.py ffi-calls   the generated Dart calls the core library only
                              where the mock core can stand in, see below
    app_checks.py l10n        every feature's texts exist in every language,
                              with the same placeholders
    app_checks.py host-core   the tests that need the core library are where
                              CI runs them

ffi-calls: only instance methods of opaque Rust types are abstract in the
generated Dart; their implementation classes live in frb_generated*.dart.
Static methods, free functions and methods of data types are written into
the api/ files and call ``RustLib.instance.api`` directly, which a mock
cannot intercept. So outside frb_generated*.dart only the entry points in
``ALLOWED_DIRECT_CALLS`` may do that (core/usir-ffi/src/api/mod.rs).

host-core: the app pipeline leaves out the tests with this tag, and the
bindings pipeline runs those of app/test/host_core/.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
GENERATED = Path("app/lib/core_api/generated")
FEATURES = Path("app/lib/features")
TESTS = Path("app/test")
HOST_CORE = TESTS / "host_core"

# UsirApp.open and the self-check, which exist only in the real core.
ALLOWED_DIRECT_CALLS = {"crateApiAppUsirAppOpen", "crateApiSelfcheckRunSelfcheck"}
DIRECT_CALL_RE = re.compile(r"RustLib\.instance\.api\.(\w+)")

TEMPLATE_LANGUAGE = "zh"


def direct_calls(root: Path = REPO_ROOT) -> list[tuple[str, int, str]]:
    """(file, line, function) of every call that bypasses the opaque types."""
    found = []
    for file in sorted((root / GENERATED).rglob("*.dart")):
        if file.name.startswith("frb_generated"):
            continue
        for number, line in enumerate(file.read_text(encoding="utf-8").splitlines(), 1):
            for match in DIRECT_CALL_RE.finditer(line):
                found.append((file.relative_to(root).as_posix(), number, match.group(1)))
    return found


def check_ffi_calls(root: Path = REPO_ROOT) -> list[str]:
    calls = direct_calls(root)
    errors = [
        f"{file}:{line}: {name} calls the core library directly; the mock core "
        "cannot stand in for it. Make it an instance method of an interface "
        "object (core/usir-ffi/src/api/mod.rs)."
        for file, line, name in calls
        if name not in ALLOWED_DIRECT_CALLS
    ]
    seen = {name for _, _, name in calls}
    errors += [
        f"{name} is allowed but no longer generated; remove it from ALLOWED_DIRECT_CALLS"
        for name in sorted(ALLOWED_DIRECT_CALLS - seen)
    ]
    return errors


def placeholders(message: str) -> set[str]:
    """The top-level ICU placeholders of a message, such as ``userId`` in
    ``已登录：{userId}`` or ``count`` in ``{count, plural, ...}``."""
    names: set[str] = set()
    depth = 0
    i = 0
    while i < len(message):
        char = message[i]
        if char == "'":
            # ICU quoting: '{' is a literal brace; '' is a quote.
            end = message.find("'", i + 1)
            i = len(message) if end < 0 else end + 1
            continue
        if char == "{":
            if depth == 0:
                match = re.match(r"\s*(\w+)", message[i + 1 :])
                if match:
                    names.add(match.group(1))
            depth += 1
        elif char == "}":
            depth = max(0, depth - 1)
        i += 1
    return names


def messages(arb: dict) -> dict[str, str]:
    return {key: value for key, value in arb.items() if not key.startswith("@")}


def check_l10n(root: Path = REPO_ROOT) -> list[str]:
    errors: list[str] = []
    for l10n in sorted((root / FEATURES).glob("*/l10n")):
        feature = l10n.parent.name
        where = l10n.relative_to(root).as_posix()
        arbs = {path.stem.removeprefix(f"{feature}_"): path for path in sorted(l10n.glob("*.arb"))}
        for path in l10n.glob("*.arb"):
            if not path.stem.startswith(f"{feature}_"):
                errors.append(f"{where}/{path.name}: ARB files here are named {feature}_<language>.arb")
        if TEMPLATE_LANGUAGE not in arbs or "en" not in arbs:
            errors.append(f"{where}: needs {feature}_{TEMPLATE_LANGUAGE}.arb and {feature}_en.arb")
            continue
        loaded = {}
        for language, path in arbs.items():
            try:
                loaded[language] = json.loads(path.read_text(encoding="utf-8"))
            except json.JSONDecodeError as error:
                errors.append(f"{where}/{path.name}: not valid JSON: {error}")
        if TEMPLATE_LANGUAGE not in loaded:
            continue
        template = loaded[TEMPLATE_LANGUAGE]
        base = messages(template)
        for key in base:
            if not template.get(f"@{key}", {}).get("description"):
                errors.append(f"{where}/{feature}_{TEMPLATE_LANGUAGE}.arb: {key} has no description")
        for language, arb in loaded.items():
            name = f"{where}/{feature}_{language}.arb"
            if arb.get("@@locale") != language:
                errors.append(f"{name}: @@locale must be {language!r}")
            if language == TEMPLATE_LANGUAGE:
                continue
            texts = messages(arb)
            for key in sorted(base.keys() - texts.keys()):
                errors.append(f"{name}: missing {key}")
            for key in sorted(texts.keys() - base.keys()):
                errors.append(f"{name}: {key} is not in the template {feature}_{TEMPLATE_LANGUAGE}.arb")
            for key in sorted(base.keys() & texts.keys()):
                want, got = placeholders(base[key]), placeholders(texts[key])
                if want != got:
                    errors.append(
                        f"{name}: {key} has placeholders {sorted(got)}, the template {sorted(want)}"
                    )
    return errors


def check_host_core(root: Path = REPO_ROOT) -> list[str]:
    return [
        f"{file.relative_to(root).as_posix()}: has the tag host-core and is not in {HOST_CORE}/, "
        "so that no pipeline runs it"
        for file in sorted((root / TESTS).rglob("*_test.dart"))
        if "'host-core'" in file.read_text(encoding="utf-8") and root / HOST_CORE not in file.parents
    ]


CHECKS = {"ffi-calls": check_ffi_calls, "l10n": check_l10n, "host-core": check_host_core}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("check", choices=list(CHECKS))
    args = parser.parse_args(argv)
    errors = CHECKS[args.check]()
    for error in errors:
        print(f"::error::{error}")
    if errors:
        return 1
    print(f"{args.check}: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
