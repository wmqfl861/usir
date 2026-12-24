# SPDX-License-Identifier: AGPL-3.0-only
import json
from pathlib import Path

from app_checks import check_ffi_calls, check_host_core, check_l10n, placeholders


def write(root: Path, path: str, text: str) -> None:
    file = root / path
    file.parent.mkdir(parents=True, exist_ok=True)
    file.write_text(text, encoding="utf-8")


def generated(root: Path, extra: str = "") -> None:
    write(
        root,
        "app/lib/core_api/generated/api/app.dart",
        "static Future<UsirApp> open() => RustLib.instance.api.crateApiAppUsirAppOpen();\n" + extra,
    )
    write(
        root,
        "app/lib/core_api/generated/api/selfcheck.dart",
        "Future<SelfcheckReport> runSelfcheck() => RustLib.instance.api.crateApiSelfcheckRunSelfcheck();\n",
    )
    # The implementation classes may call anything.
    write(
        root,
        "app/lib/core_api/generated/frb_generated.dart",
        "String coreVersion() => RustLib.instance.api.crateApiAppUsirAppCoreVersion(that: this);\n",
    )


def test_only_the_entry_points_call_the_core_directly(tmp_path: Path) -> None:
    generated(tmp_path)
    assert check_ffi_calls(tmp_path) == []


def test_a_free_function_or_static_method_is_reported(tmp_path: Path) -> None:
    generated(tmp_path, "static Future<Notice> make() => RustLib.instance.api.crateApiAppNoticeMake();\n")
    errors = check_ffi_calls(tmp_path)
    assert len(errors) == 1
    assert errors[0].startswith("app/lib/core_api/generated/api/app.dart:2: crateApiAppNoticeMake")


def test_an_allowed_entry_point_that_is_gone_is_reported(tmp_path: Path) -> None:
    generated(tmp_path)
    (tmp_path / "app/lib/core_api/generated/api/selfcheck.dart").unlink()
    assert check_ffi_calls(tmp_path) == [
        "crateApiSelfcheckRunSelfcheck is allowed but no longer generated; remove it from ALLOWED_DIRECT_CALLS"
    ]


def test_placeholders() -> None:
    assert placeholders("已登录：{userId}") == {"userId"}
    assert placeholders("{count, plural, =0{没有} other{{count} 条}}") == {"count"}
    assert placeholders("'{'literal'}' and {name}") == {"name"}
    assert placeholders("no placeholders") == set()


def arb(root: Path, feature: str, language: str, data: dict) -> None:
    write(root, f"app/lib/features/{feature}/l10n/{feature}_{language}.arb", json.dumps(data, ensure_ascii=False))


def test_matching_languages_pass(tmp_path: Path) -> None:
    arb(tmp_path, "me", "zh", {
        "@@locale": "zh",
        "meSignedIn": "已登录：{userId}",
        "@meSignedIn": {"description": "Logged in.", "placeholders": {"userId": {"type": "String"}}},
    })
    arb(tmp_path, "me", "en", {"@@locale": "en", "meSignedIn": "Signed in as {userId}"})
    assert check_l10n(tmp_path) == []


def test_differences_between_languages_are_reported(tmp_path: Path) -> None:
    arb(tmp_path, "me", "zh", {
        "@@locale": "zh",
        "meTitle": "我的",
        "@meTitle": {"description": "Title."},
        "meSignedIn": "已登录：{userId}",
        "@meSignedIn": {"description": "Logged in."},
        "meHelp": "帮助",
    })
    arb(tmp_path, "me", "en", {"@@locale": "en", "meSignedIn": "Signed in as {user}", "meExtra": "Extra"})
    assert check_l10n(tmp_path) == [
        "app/lib/features/me/l10n/me_zh.arb: meHelp has no description",
        "app/lib/features/me/l10n/me_en.arb: missing meHelp",
        "app/lib/features/me/l10n/me_en.arb: missing meTitle",
        "app/lib/features/me/l10n/me_en.arb: meExtra is not in the template me_zh.arb",
        "app/lib/features/me/l10n/me_en.arb: meSignedIn has placeholders ['user'], the template ['userId']",
    ]


def test_a_feature_needs_both_languages(tmp_path: Path) -> None:
    arb(tmp_path, "messages", "zh", {"@@locale": "zh"})
    assert check_l10n(tmp_path) == [
        "app/lib/features/messages/l10n: needs messages_zh.arb and messages_en.arb"
    ]


def test_the_repository_passes() -> None:
    assert check_ffi_calls() == []
    assert check_l10n() == []


def test_the_tests_with_the_core_library_are_in_one_place(tmp_path: Path) -> None:
    tagged = "@Tags(['host-core'])\nlibrary;\n"
    write(tmp_path, "app/test/host_core/push_test.dart", tagged)
    write(tmp_path, "app/test/messages/chat_test.dart", "void main() {}\n")
    assert check_host_core(tmp_path) == []
    write(tmp_path, "app/test/messages/real_test.dart", tagged)
    errors = check_host_core(tmp_path)
    assert len(errors) == 1 and errors[0].startswith("app/test/messages/real_test.dart: ")
