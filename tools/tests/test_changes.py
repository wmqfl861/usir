# SPDX-License-Identifier: AGPL-3.0-only
import re
import subprocess
from pathlib import Path

import pytest

import changes
from changes import follow, load_config, select

WORKFLOWS = Path(__file__).resolve().parents[2] / ".github" / "workflows"


def test_paths_select_their_pipelines() -> None:
    config = load_config()
    assert select(config, ["core/usir-dm/src/lib.rs"]) == ["core", "integration", "bindings"]
    assert select(config, ["server/synapse-modules/usir_synapse_dev/module.py"]) == [
        "server",
        "integration",
    ]
    assert select(config, ["docs/status/wp3.md"]) == []
    # And the public keys of the server's releases are in there.
    assert set(select(config, ["contracts/constants.yaml", "web/admin/index.html"])) == {
        "contracts",
        "server",
        "web",
        "release",
    }


def test_generated_constants_trigger_the_contracts_pipeline() -> None:
    config = load_config()
    assert "contracts" in select(config, ["core/usir-types/src/constants.rs"])
    assert "contracts" in select(config, ["app/lib/generated/usir_constants.g.dart"])


def test_the_frame_generator_and_its_output_trigger_the_contracts_pipeline() -> None:
    # tools/gen.sh --check runs core/usir-dm/protogen (WP5): hand edits of the
    # generated frames, or a change of the generator, must reach that check.
    config = load_config()
    core = select(config, ["core/usir-dm/src/delivery/mod.rs"])
    assert core == ["core", "integration", "bindings"]
    assert select(config, ["core/usir-dm/src/frame/v1.rs"]) == ["contracts", *core]
    assert select(config, ["core/usir-dm/protogen/Cargo.lock"]) == ["contracts", *core]


def test_a_change_of_a_script_runs_the_pipelines_that_use_it() -> None:
    # #900 gave the script that clears the caches another name, and then a change of it
    # ran none of the pipelines whose caches it clears.
    config = load_config()
    for name in config.pipelines:
        lines = (WORKFLOWS / f"{name}.yml").read_text(encoding="utf-8").splitlines()
        steps = "\n".join(line for line in lines if not line.lstrip().startswith("#"))
        for path in set(re.findall(r"\btools/[\w./-]+\.(?:gradle|mjs|py|sh|txt)\b", steps)):
            assert name in select(config, [path]), f"{name}.yml uses {path}"


def test_releases_have_their_own_pipeline() -> None:
    config = load_config()
    assert select(config, ["tools/release/sign.html"]) == ["tools", "release"]
    assert select(config, [".github/workflows/release.yml"]) == ["tools", "release"]
    assert "release" in select(config, ["contracts/testvectors/server-release/manifest.json"])
    assert "release" not in select(config, ["tools/ci/owners.py", "contracts/testvectors/links/links.json"])
    assert "release" in select(config, ["server/deploy/signed-release.json"])
    # It has to have what the installer uses, and CI installs a server from it.
    assert "release" in select(config, ["server/deploy/install.sh"])
    assert "release" in select(config, ["server/directory/Dockerfile.dockerignore"])
    for script in ("server_package.py", "server_package.txt", "trial_release.py", "check_upgrade.sh"):
        assert "server" in select(config, [f"tools/release/{script}"])


def test_the_directory_has_its_own_pipeline() -> None:
    config = load_config()
    # And the dev environment's smoke test, which builds the directory's image.
    assert select(config, ["server/directory/src/api.rs"]) == ["server", "directory"]
    # integration runs too: it tests the core library against the dev environment;
    # and tools, whose tests check that the dev servers keep the configuration baseline.
    assert select(config, ["server/deploy/dev/compose.yaml"]) == ["server", "integration", "tools"]
    assert select(config, ["server/README.md"]) == ["server"]
    assert set(select(config, ["core/usir-types/src/error_codes.rs"])) >= {"contracts", "directory"}
    assert select(config, ["contracts/testvectors/signing/canonical-json.json"]) == [
        "contracts",
        "server",
        "directory",
        "core",
        "web",
        "release",
    ]


def test_the_core_library_runs_when_its_test_vectors_change() -> None:
    config = load_config()
    assert select(config, ["contracts/testvectors/identity/derive.json"]) == [
        "contracts",
        "server",
        "core",
    ]
    assert select(config, ["contracts/formats/bip39/english.txt"]) == ["contracts", "core"]
    assert select(config, ["contracts/formats/identity.md"]) == ["contracts"]


def test_the_website_runs_when_its_link_vectors_or_browser_check_change() -> None:
    # web's site job: the website's tests and its browser check read the link vectors.
    config = load_config()
    assert set(select(config, ["contracts/testvectors/links/links.json"])) == {
        "contracts",
        "server",
        "core",
        "web",
    }
    assert select(config, ["tests/e2e/wp10/browser/site.mjs"]) == ["web"]
    assert "web" not in select(config, ["contracts/testvectors/identity/derive.json"])


def test_the_website_runs_when_what_its_self_hosting_guide_quotes_changes() -> None:
    # web/site/test/content.test.ts (WP10): the guide's install options, usir-admin's
    # commands and the settings it names, and the download line follow WP1's files,
    # so a change there must run the website's tests, not wait for the next web PR.
    config = load_config()
    for path in [
        "server/deploy/install.sh",
        "server/deploy/backup.sh",
        "server/deploy/README.md",
        "server/synapse-modules/usir_synapse/auth/admin_cli.py",
        "server/synapse-modules/usir_synapse/auth/service.py",
        "server/synapse-modules/usir_synapse/governance/accounts.py",
        "server/synapse-modules/usir_synapse/relay/service.py",
        "server/synapse-modules/usir_synapse/relay/traffic.py",
    ]:
        assert {"server", "web"} <= set(select(config, [path])), path
    # rules.test.ts: the proxy that serves the website follows the website's rules.
    assert {"server", "web"} <= set(select(config, ["server/deploy/ingress/website.caddy"]))
    assert "web" not in select(config, ["server/synapse-modules/usir_synapse/dm/rules.py"])
    assert "web" not in select(config, ["server/deploy/selfcheck.py"])
    assert "web" not in select(config, ["server/deploy/dev/compose.yaml"])


def test_the_website_runs_when_the_auth_contract_its_tests_read_changes() -> None:
    # web/site/test/pow.test.ts reads client-auth.yaml's proof-of-work example and
    # reauth.test.ts the vectors of oidc-nonce/ (WP10): WP1's changes run them at once.
    config = load_config()
    assert select(config, ["contracts/http/client-auth.yaml"]) == ["contracts", "server", "web"]
    for path in ["contracts/testvectors/oidc-nonce/reauth.json", "contracts/testvectors/oidc-nonce/nonce.json"]:
        assert select(config, [path]) == ["contracts", "server", "core", "web"], path
    assert "web" not in select(config, ["contracts/http/client-community.yaml"])
    assert "web" not in select(config, ["contracts/testvectors/identity/key-login.json"])


def test_the_web_pages_run_when_a_contract_their_tests_read_changes() -> None:
    # The website's tests of signed releases, and the back end's of reports and its log (WP10).
    config = load_config()
    for path in [
        "contracts/formats/server-release.md",
        "contracts/formats/android-release.schema.json",
        "contracts/testvectors/server-release/manifest.json",
        "contracts/testvectors/report/megolm-evidence.json",
        "contracts/http/admin-governance.yaml",
        "contracts/http/public-governance.yaml",
    ]:
        assert "web" in select(config, [path]), path


def test_the_server_runs_when_a_contract_its_tests_read_changes() -> None:
    # The module tests read the OpenAPI files, the event schemas and the test vectors;
    # a contract change that breaks them must not wait for the next server PR.
    config = load_config()
    for path in [
        "contracts/http/client-auth.yaml",
        "contracts/events/defs.schema.json",
        "contracts/testvectors/identity/key-login.json",
        "contracts/testvectors/oidc-nonce/reauth.json",
    ]:
        assert "server" in select(config, [path]), path
    assert "server" not in select(config, ["contracts/formats/identity.md"])
    assert "server" not in select(config, ["contracts/proto/usir/p2p/v1/frame.proto"])
    # What the steps of the launch are checked against (WP10), and they themselves.
    for path in ["docs/launch.md", "contracts/constants.yaml", "tools/gen_constants.py"]:
        assert "server" in select(config, [path]), path


def test_the_server_runs_when_a_check_of_its_install_job_changes() -> None:
    # server.yml's install job runs WP1's scripts against the server it installed.
    config = load_config()
    for path in [
        "tests/e2e/wp1/backup_restore.sh",
        "tests/e2e/wp1/restore_clients.py",
        "tests/e2e/wp1/push_gateway.sh",
        "tests/e2e/wp1/push_gateway.py",
    ]:
        assert select(config, [path]) == ["server"], path
    assert select(config, ["tests/e2e/wp1/resources.py"]) == []
    # The network that job installs it in.
    assert select(config, ["tools/ci/own-network.sh"]) == ["server", "tools"]


def test_the_server_runs_when_the_website_that_it_builds_changes() -> None:
    # install.sh builds it. The deployment's tests (WP10) read its Dockerfile, its texts and
    # the settings of its build, which publish-site.sh writes.
    config = load_config()
    for path in ["web/site/Dockerfile", "web/site/tools/config.ts", "web/site/content/zh/rules.md"]:
        assert select(config, [path])[:1] == ["server"] and "web" in select(config, [path]), path


def test_the_trace_table_is_checked_by_the_tools_pipeline() -> None:
    config = load_config()
    assert select(config, ["docs/trace/04-accounts.md"]) == ["tools"]


def test_what_ships_is_checked_for_trackers_when_its_packages_change() -> None:
    # tools/tests/test_no_tracking.py
    config = load_config()
    for path in (
        "app/pubspec.lock",
        "app/licenses/gradle.yaml",
        "core/Cargo.lock",
        "server/directory/Cargo.lock",
        "web/admin/package-lock.json",
        "web/site/package-lock.json",
    ):
        assert "tools" in select(config, [path]), path


def test_orchestrator_changes_run_everything() -> None:
    config = load_config()
    assert select(config, [".github/workflows/ci.yml"]) == list(config.pipelines)


def test_workflow_files_run_their_own_pipeline() -> None:
    config = load_config()
    assert set(select(config, [".github/workflows/server.yml"])) == {"server", "tools"}


def test_core_scripts_run_the_core_pipeline() -> None:
    config = load_config()
    assert set(select(config, ["tools/ci/core_deps.py"])) == {"core", "tools"}
    assert set(select(config, ["tools/ci/android-env.sh"])) == {"core", "tools"}


def test_both_sides_run_the_core_library_against_the_dev_server() -> None:
    # The core library's devserver tests expect what the modules do.
    config = load_config()
    for path in (
        "core/usir-community/tests/devserver.rs",
        "server/synapse-modules/usir_synapse/community/joins.py",
        "tools/dev/env.sh",
        "server/deploy/dev/compose.yaml",
    ):
        assert "integration" in select(config, [path]), path
    assert "integration" not in select(config, ["server/synapse-modules/tests/community/test_joins.py"])
    # The rest of the core pipeline has nothing to do with the server.
    assert "core" not in select(config, ["server/synapse-modules/usir_synapse/module.py"])
    assert "core" not in select(config, ["server/deploy/dev/compose.yaml"])


def test_what_a_pipeline_runs_of_the_end_to_end_tests_starts_it() -> None:
    # Before, each file had to be named, and three of these were not (#1149).
    config = load_config()
    for path in (
        "tests/e2e/wp7/app.sh",
        "tests/e2e/wp10/app_suspended.py",
        "tests/e2e/wp10/devenv.py",
        "app/integration_test/suspended_test.dart",
        "app/test/scenarios/suspension.dart",
        "app/test/support/clipboard.dart",
    ):
        assert "integration" in select(config, [path]), path
    # The same scenarios on an emulator, at night, and the tests that run elsewhere.
    for path in ("tests/e2e/wp7/android_app.sh", "app/integration_test/system_test.dart"):
        assert "integration" not in select(config, [path]), path
    assert select(config, ["tests/e2e/wp1/push_gateway.py"]) == ["server"]


def test_follow_finds_what_is_run_and_imported(tmp_path: Path) -> None:
    files = {
        ".github/workflows/x.yml": '# tests/e2e/wp1/no.sh\nrun: "$second/tests/e2e/wp1/a.sh" -v\n',
        "tests/e2e/wp1/a.sh": 'python3 "$here/b.py"\nflutter test integration_test/d_test.dart\n',
        "tests/e2e/wp1/b.py": '"""Not no.py."""\nimport os\nfrom c import C\n',
        "tests/e2e/wp1/c.py": 'C = "tests/e2e/wp2/c.sh"\n',
        "tests/e2e/wp2/c.sh": "  # integration_test/no_test.dart\n",
        "app/integration_test/d_test.dart": "import 'package:no/no.dart';\nimport '../test/e.dart';\n",
        "app/test/e.dart": "// import 'no.dart';\npart 'f.dart';\n",
        "app/test/f.dart": "",
    }
    not_run = "tests/e2e/wp1/no.sh tests/e2e/wp1/no.py app/integration_test/no_test.dart app/test/no.dart"
    for path, text in {**files, **dict.fromkeys(not_run.split(), "")}.items():
        (tmp_path / path).parent.mkdir(parents=True, exist_ok=True)
        (tmp_path / path).write_text(text)
    found = follow(".github/workflows/x.yml", tmp_path)
    assert {path for path in found if (tmp_path / path).exists()} == set(files)
    # Whoever takes away what is still in use finds out, too.
    (tmp_path / "tests/e2e/wp1/c.py").unlink()
    assert "tests/e2e/wp1/c.py" in follow(".github/workflows/x.yml", tmp_path)
    with pytest.raises(ValueError, match="no such file"):
        follow(".github/workflows/y.yml", tmp_path)


def test_the_dev_configs_are_checked_against_the_baseline() -> None:
    # tools/tests/test_dev_config.py: no later file replaces a key of baseline.yaml.
    config = load_config()
    assert "tools" in set(select(config, ["server/deploy/dev/synapse/baseline.yaml"]))
    assert "tools" in set(select(config, ["server/deploy/dev/synapse/common.yaml"]))
    assert "tools" not in set(select(config, ["server/deploy/dev/ingress/Caddyfile"]))


def test_the_app_runs_what_a_change_can_break() -> None:
    """Its own tests take minutes and run on the mock core, so that a change of the core
    library alone cannot break them."""
    config = load_config()
    for path in ("core/usir-ffi/src/api/app.rs", "core/Cargo.lock"):
        selected = select(config, [path])
        assert "bindings" in selected and "app" not in selected, path
    assert select(config, ["app/lib/main.dart"]) == ["app", "bindings"]
    assert select(config, ["app/test/host_core/push_test.dart"]) == ["app", "bindings"]
    for script, runs in (
        ("tools/gen_ffi.sh", {"bindings"}),
        ("tools/gen_l10n.sh", {"app"}),
        ("tools/ci/app_checks.py", {"app"}),
        ("tools/ci/app_licenses.py", {"licenses"}),
        ("tools/fonts/golden_font.py", {"app", "font"}),
    ):
        assert set(select(config, [script])) == runs | {"tools"}, script
    for path in (
        "app/pubspec.lock",
        "app/ios/Runner.xcodeproj/project.pbxproj",
        "app/android/app/build.gradle.kts",
        "app/rust_builder/android/build.gradle",
        "app/licenses/gradle.yaml",
        "app/.flutter-version",
    ):
        assert "licenses" in select(config, [path]), path
    assert "font" in select(config, ["app/test/fonts/extra-characters.txt"])


# ---------------------------------------------------------------------------
# --green, on a throwaway git repository


def _git(repo: Path, *argv: str) -> str:
    return subprocess.run(
        ["git", *argv], cwd=repo, check=True, capture_output=True, text=True
    ).stdout.strip()


def _commit(repo: Path, path: str) -> str:
    file = repo / path
    file.parent.mkdir(parents=True, exist_ok=True)
    file.write_text(path, encoding="utf-8")
    _git(repo, "add", "-A")
    _git(repo, "commit", "-q", "-m", path)
    return _git(repo, "rev-parse", "HEAD")


@pytest.fixture
def repo(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> Path:
    repo = tmp_path / "repo"
    repo.mkdir()
    _git(repo, "init", "-q", "-b", "main")
    _git(repo, "config", "user.name", "ci")
    _git(repo, "config", "user.email", "ci@example.invalid")
    _git(repo, "config", "commit.gpgsign", "false")
    monkeypatch.chdir(repo)
    monkeypatch.delenv("GITHUB_OUTPUT", raising=False)
    return repo


def _since_green(tmp_path: Path, green: list[str], head: str, capsys) -> list[str]:
    listed = tmp_path / "green.txt"
    listed.write_text("".join(f"{sha}\n" for sha in green), encoding="utf-8")
    assert changes.main(["--green", str(listed), "--head", head, "--list"]) == 0
    return capsys.readouterr().out.split()


def test_a_run_on_main_covers_the_commits_whose_run_was_dropped(
    repo: Path, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    first = _commit(repo, "README.md")
    green = _commit(repo, "web/site/index.html")
    _commit(repo, "core/usir-dm/src/lib.rs")  # merged, and its run dropped
    head = _commit(repo, "docs/status/wp0.md")
    # On its own the last push needs no pipeline.
    assert changes.main(["--base", f"{head}^", "--head", head, "--list"]) == 0
    assert capsys.readouterr().out.split() == []
    dropped = select(load_config(), ["core/usir-dm/src/lib.rs"])
    assert _since_green(tmp_path, [green, first], head, capsys) == dropped
    # The head itself does not count: a second run of it looks at the same changes.
    assert _since_green(tmp_path, [head, green, first], head, capsys) == dropped


def test_only_a_green_commit_in_the_history_counts(
    repo: Path, tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    green = _commit(repo, "README.md")
    head = _commit(repo, "app/lib/main.dart")
    later = _commit(repo, "core/usir-dm/src/lib.rs")
    # A second run of an older commit, after newer ones passed; and one this clone lacks.
    assert _since_green(tmp_path, ["0" * 40, later, green], head, capsys) == ["app", "bindings"]
    # GitHub did not say: everything runs.
    assert _since_green(tmp_path, [], head, capsys) == list(load_config().pipelines)
    assert _since_green(tmp_path, [later], head, capsys) == list(load_config().pipelines)
