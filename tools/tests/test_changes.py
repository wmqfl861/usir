# SPDX-License-Identifier: AGPL-3.0-only
from changes import load_config, select


def test_paths_select_their_pipelines() -> None:
    config = load_config()
    assert select(config, ["core/usir-dm/src/lib.rs"]) == ["core"]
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
