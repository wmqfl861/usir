# SPDX-License-Identifier: AGPL-3.0-only
from changes import load_config, select


def test_paths_select_their_pipelines() -> None:
    config = load_config()
    # The app runs too: its bindings, mock core and scenarios depend on core/.
    assert select(config, ["core/usir-dm/src/lib.rs"]) == ["core", "app"]
    assert select(config, ["server/synapse-modules/usir_synapse_dev/module.py"]) == ["server"]
    assert select(config, ["docs/status/wp3.md"]) == []
    assert set(select(config, ["contracts/constants.yaml", "web/site/index.html"])) == {
        "contracts",
        "web",
    }


def test_generated_constants_trigger_the_contracts_pipeline() -> None:
    config = load_config()
    assert "contracts" in select(config, ["core/usir-types/src/constants.rs"])
    assert "contracts" in select(config, ["app/lib/generated/usir_constants.g.dart"])


def test_the_frame_generator_and_its_output_trigger_the_contracts_pipeline() -> None:
    # tools/gen.sh --check runs core/usir-dm/protogen (WP5): hand edits of the
    # generated frames, or a change of the generator, must reach that check.
    # The app runs for every change of core/ as well.
    config = load_config()
    assert select(config, ["core/usir-dm/src/frame/v1.rs"]) == ["contracts", "core", "app"]
    assert select(config, ["core/usir-dm/protogen/Cargo.lock"]) == ["contracts", "core", "app"]
    assert select(config, ["core/usir-dm/src/delivery/mod.rs"]) == ["core", "app"]


def test_the_directory_has_its_own_pipeline() -> None:
    config = load_config()
    # And the dev environment's smoke test, which builds the directory's image.
    assert select(config, ["server/directory/src/api.rs"]) == ["server", "directory"]
    # core runs too: its devserver job tests the Matrix client against the dev environment;
    # and tools, whose tests check that the dev servers keep the configuration baseline.
    assert select(config, ["server/deploy/dev/compose.yaml"]) == ["server", "core", "tools"]
    assert select(config, ["server/README.md"]) == ["server"]
    assert set(select(config, ["core/usir-types/src/error_codes.rs"])) >= {"contracts", "directory"}
    assert select(config, ["contracts/testvectors/signing/canonical-json.json"]) == [
        "contracts",
        "server",
        "directory",
        "core",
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
        "server/deploy/README.md",
        "server/synapse-modules/usir_synapse/auth/admin_cli.py",
        "server/synapse-modules/usir_synapse/auth/service.py",
        "server/synapse-modules/usir_synapse/relay/service.py",
        "server/synapse-modules/usir_synapse/relay/traffic.py",
    ]:
        assert select(config, [path]) == ["server", "web"], path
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


def test_the_server_runs_when_the_backup_drill_of_its_install_job_changes() -> None:
    # server.yml's install job runs WP1's script against the server it installed.
    config = load_config()
    for path in ["tests/e2e/wp1/backup_restore.sh", "tests/e2e/wp1/restore_clients.py"]:
        assert select(config, [path]) == ["server"], path
    assert select(config, ["tests/e2e/wp1/resources.py"]) == []


def test_the_trace_table_is_checked_by_the_tools_pipeline() -> None:
    config = load_config()
    assert select(config, ["docs/trace/04-accounts.md"]) == ["tools"]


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


def test_dev_environment_changes_run_the_core_pipeline() -> None:
    # core's devserver job tests the Matrix client against the dev server.
    config = load_config()
    assert "core" in set(select(config, ["tools/dev/env.sh"]))
    assert "core" in set(select(config, ["server/deploy/dev/compose.yaml"]))
    assert "core" not in set(select(config, ["server/synapse-modules/usir_synapse/module.py"]))


def test_the_dev_configs_are_checked_against_the_baseline() -> None:
    # tools/tests/test_dev_config.py: no later file replaces a key of baseline.yaml.
    config = load_config()
    assert "tools" in set(select(config, ["server/deploy/dev/synapse/baseline.yaml"]))
    assert "tools" in set(select(config, ["server/deploy/dev/synapse/common.yaml"]))
    assert "tools" not in set(select(config, ["server/deploy/dev/ingress/Caddyfile"]))


def test_the_app_pipeline_covers_the_core_library_and_its_scripts() -> None:
    config = load_config()
    assert "app" in select(config, ["core/usir-ffi/src/api/app.rs"])
    assert "app" in select(config, ["core/Cargo.lock"])
    for script in (
        "tools/gen_ffi.sh",
        "tools/gen_l10n.sh",
        "tools/ci/app_checks.py",
        "tools/ci/app_licenses.py",
        "tools/fonts/golden_font.py",
    ):
        assert set(select(config, [script])) == {"app", "tools"}, script
    assert select(config, ["app/lib/main.dart"]) == ["app"]
