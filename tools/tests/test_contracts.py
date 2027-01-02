# SPDX-License-Identifier: AGPL-3.0-only
import json
import shutil
import subprocess
import sys
from pathlib import Path

import contracts
import owners as owners_mod
import pytest

ROOT = Path(__file__).resolve().parents[2]
COMMUNITY = "contracts/events/community/org.usir.community.schema.json"
DEV_HTTP = "contracts/http/dev.yaml"
FRAME_PROTO = "contracts/proto/usir/p2p/v1/frame.proto"


# ---------------------------------------------------------------------------
# validate


@pytest.fixture(scope="module")
def made_vectors() -> dict[str, dict]:
    """The test vectors, made once: a backup file's take seconds (Argon2id)."""
    import generate  # tools/testvectors is on sys.path once contracts is imported

    return {rel: make() for rel, make in generate.all_generators().items()}


@pytest.fixture
def tree(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, made_vectors: dict[str, dict]) -> Path:
    """A copy of contracts/ and OWNERS.yaml to break on purpose."""
    import generate

    makers = {rel: lambda data=data: data for rel, data in made_vectors.items()}
    monkeypatch.setattr(generate, "all_generators", lambda: makers)
    shutil.copytree(ROOT / "contracts", tmp_path / "contracts")
    shutil.copy(ROOT / "OWNERS.yaml", tmp_path / "OWNERS.yaml")
    return tmp_path


def _validate(root: Path, capsys: pytest.CaptureFixture[str]) -> tuple[int, str]:
    code = contracts.main(["--root", str(root), "validate"])
    captured = capsys.readouterr()
    return code, captured.out + captured.err


def _edit_json(path: Path, change) -> None:
    doc = json.loads(path.read_text(encoding="utf-8"))
    change(doc)
    path.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def _replace(path: Path, old: str, new: str) -> None:
    text = path.read_text(encoding="utf-8")
    assert old in text, f"{old!r} not in {path}"
    path.write_text(text.replace(old, new), encoding="utf-8")


def test_the_repository_contracts_validate(capsys: pytest.CaptureFixture[str]) -> None:
    code, output = _validate(ROOT, capsys)
    assert code == 0, output
    assert "contracts ok" in output


def test_an_unchanged_copy_validates(tree: Path, capsys: pytest.CaptureFixture[str]) -> None:
    code, output = _validate(tree, capsys)
    assert code == 0, output


def _set_example_join_mode(doc: dict) -> None:
    doc["examples"][0]["join_mode"] = "everyone"


def _set_id(doc: dict) -> None:
    doc["$id"] = "https://example.invalid/community.json"


def _absolute_ref(doc: dict) -> None:
    doc["properties"]["v"] = {"$ref": "https://schemas.usir.invalid/events/defs.schema.json#/$defs/v"}


def _ref_outside_contracts(doc: dict) -> None:
    doc["properties"]["v"] = {"$ref": "../../../OWNERS.yaml"}


def _set_owner(doc: dict) -> None:
    doc["x-usir"]["owner"] = "wp3"


def _set_title(doc: dict) -> None:
    doc["title"] = "org.usir.other"


def _drop_examples(doc: dict) -> None:
    del doc["examples"]


def _set_kind(doc: dict) -> None:
    doc["x-usir"]["kind"] = "message"


@pytest.mark.parametrize(
    ("change", "message"),
    [
        (_set_example_join_mode, "examples[0] does not validate"),
        (_set_id, "remove $id: a schema is identified by its path in the repository"),
        (_absolute_ref, ("$ref at /properties/v: 'https://schemas.usir.invalid/events/defs.schema.json#/$defs/v' "
                        "must be a relative path, never an absolute address")),
        (_ref_outside_contracts, "$ref at /properties/v: '../../../OWNERS.yaml' points to no file inside contracts/"),
        (_set_owner, "x-usir.owner is 'wp3', OWNERS.yaml says wp2"),
        (_set_title, "title must be the file's event type 'org.usir.community'"),
        (_drop_examples, "needs at least one example"),
        (_set_kind, "x-usir.kind must be one of"),
    ],
)
def test_schema_problems_are_reported(
    tree: Path, capsys: pytest.CaptureFixture[str], change, message: str
) -> None:
    _edit_json(tree / COMMUNITY, change)
    code, output = _validate(tree, capsys)
    assert code == 1
    assert f"{COMMUNITY}: {message}" in output


def test_an_example_with_a_broken_reference_is_reported(
    tree: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    def change(doc: dict) -> None:
        doc["properties"]["owner"] = {"$ref": "../defs.schema.json#/$defs/nope"}

    _edit_json(tree / COMMUNITY, change)
    code, output = _validate(tree, capsys)
    assert code == 1
    assert (
        f"{COMMUNITY}: $ref at /properties/owner: '../defs.schema.json#/$defs/nope': "
        "nothing at #/$defs/nope in contracts/events/defs.schema.json"
    ) in output
    assert f"{COMMUNITY}: examples[0]:" in output


def test_references_into_other_files_resolve_from_the_file_location(
    tree: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    # formats/ and events/identity/ refer to each other with relative paths only.
    target = tree / "contracts/events/identity/field.org.usir.identity.schema.json"
    _replace(target, '"../../formats/identity-declaration.schema.json"', '"../formats/identity-declaration.schema.json"')
    code, output = _validate(tree, capsys)
    assert code == 1
    assert "'../formats/identity-declaration.schema.json' points to no file inside contracts/" in output


PEER = "contracts/events/dm/org.usir.dm.peer.schema.json"


def _set_plaintext_source(doc: dict) -> None:
    doc["x-usir"]["plaintext_examples"][0]["source"] = "guessed"


def _drop_plaintext_examples(doc: dict) -> None:
    del doc["x-usir"]["plaintext_examples"]


def _break_envelope(doc: dict) -> None:
    doc["examples"][0]["format"] = "usir-sealed-v2"


@pytest.mark.parametrize(
    ("change", "message"),
    [
        (_set_plaintext_source, "x-usir.plaintext_examples[0] does not validate"),
        (_drop_plaintext_examples, "x-usir.plaintext_examples needs at least one example"),
        (_break_envelope, "examples[0] does not validate"),
    ],
)
def test_sealed_record_examples_are_checked(
    tree: Path, capsys: pytest.CaptureFixture[str], change, message: str
) -> None:
    _edit_json(tree / PEER, change)
    code, output = _validate(tree, capsys)
    assert code == 1
    assert f"{PEER}: {message}" in output


DEV_LOGIN_SCHEMA = "$ref at /paths/~1_usir~1client~1v1~1auth~1dev~1login/post/responses/200/content/application~1json/schema"


@pytest.mark.parametrize(
    ("old", "new", "message"),
    [
        (
            "x-usir-errors: [USIR_DEV_BAD_REQUEST, USIR_DEV_INVALID_LOCALPART]",
            "x-usir-errors: [USIR_DEV_BAD_REQUEST, USIR_DEV_NOT_REGISTERED]",
            "POST /_usir/client/v1/auth/dev/login: error code USIR_DEV_NOT_REGISTERED is not registered",
        ),
        (
            "/_usir/client/v1/auth/dev/login:",
            "/_usir/client/v1/dev/login:",
            "POST /_usir/client/v1/dev/login: path must start with /_usir/client/v1/auth/dev/",
        ),
        (
            "      operationId: devLogin\n",
            "",
            "POST /_usir/client/v1/auth/dev/login: operationId is missing",
        ),
        ("x-usir-owner: wp1", "x-usir-owner: wp2", "info.x-usir-owner is 'wp2', OWNERS.yaml says wp1"),
        ("  x-usir-status: draft\n", "", "info.x-usir-status is missing"),
        (
            "{$ref: 'common.yaml#/components/schemas/LoginResult'}",
            "{$ref: 'common.yaml#/nope'}",
            f"{DEV_LOGIN_SCHEMA}: 'common.yaml#/nope': nothing at #/nope in contracts/http/common.yaml",
        ),
        ("      security: []\n", "      security: []\n      deprecated: maybe\n", "invalid OpenAPI"),
        (
            "{$ref: 'common.yaml#/components/schemas/LoginResult'}",
            "{$ref: 'https://schemas.usir.invalid/http/common.yaml#/components/schemas/LoginResult'}",
            (f"{DEV_LOGIN_SCHEMA}: 'https://schemas.usir.invalid/http/common.yaml#/components/schemas/LoginResult' "
            "must be a relative path, never an absolute address"),
        ),
        (
            "{$ref: 'common.yaml#/components/schemas/LoginResult'}",
            "{$ref: 'common.yaml#/components/schemas/LoginResults'}",
            (f"{DEV_LOGIN_SCHEMA}: 'common.yaml#/components/schemas/LoginResults': "
            "nothing at #/components/schemas/LoginResults in contracts/http/common.yaml"),
        ),
        (
            "      security: []\n",
            "      security: [{adminSession: []}]\n",
            "POST /_usir/client/v1/auth/dev/login: security scheme adminSession is not declared",
        ),
    ],
)
def test_openapi_problems_are_reported(
    tree: Path, capsys: pytest.CaptureFixture[str], old: str, new: str, message: str
) -> None:
    _replace(tree / DEV_HTTP, old, new)
    code, output = _validate(tree, capsys)
    assert code == 1
    assert f"{DEV_HTTP}: {message}" in output


def test_operation_ids_are_unique_across_files(tree: Path, capsys: pytest.CaptureFixture[str]) -> None:
    shutil.copy(tree / DEV_HTTP, tree / "contracts/http/client-copy.yaml")
    code, output = _validate(tree, capsys)
    assert code == 1
    assert "operationId devLogin also used in" in output
    # The copy has no rule of its own in OWNERS.yaml either.
    assert "contracts/http/client-copy.yaml: not registered in OWNERS.yaml" in output


def test_a_file_name_outside_the_three_groups_is_reported(
    tree: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    (tree / DEV_HTTP).rename(tree / "contracts/http/internal.yaml")
    code, output = _validate(tree, capsys)
    assert code == 1
    assert "contracts/http/internal.yaml: file name must start with one of" in output


def test_a_new_event_directory_needs_its_own_owners_rule(
    tree: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    target = tree / "contracts/events/newdomain/org.usir.thing.schema.json"
    target.parent.mkdir()
    shutil.copy(tree / COMMUNITY, target)

    def change(doc: dict) -> None:
        doc["title"] = "org.usir.thing"
        doc["x-usir"]["owner"] = "wp0"  # what the fallback contracts/ rule says

    _edit_json(target, change)
    code, output = _validate(tree, capsys)
    assert code == 1
    assert "contracts/events/newdomain/org.usir.thing.schema.json: not registered in OWNERS.yaml" in output


def test_error_registry_problems_are_reported(tree: Path, capsys: pytest.CaptureFixture[str]) -> None:
    _replace(tree / "contracts/errors/dev.yaml", "owner: wp1", "owner: wp2")
    code, output = _validate(tree, capsys)
    assert code == 1
    assert "contracts/errors/dev.yaml: owner is wp2, OWNERS.yaml says wp1" in output


def test_a_malformed_error_file_is_reported(tree: Path, capsys: pytest.CaptureFixture[str]) -> None:
    _replace(tree / "contracts/errors/dev.yaml", "http: 400", "http: 200")
    code, output = _validate(tree, capsys)
    assert code == 1
    assert "http must be a 4xx or 5xx status" in output


def test_proto_problems_are_reported(tree: Path, capsys: pytest.CaptureFixture[str]) -> None:
    _replace(tree / FRAME_PROTO, "package usir.p2p.v1;", "package usir.p2p.v2;")
    code, output = _validate(tree, capsys)
    assert code == 1
    assert f"{FRAME_PROTO}: package must be usir.p2p.v1" in output


def test_proto_compile_errors_are_reported(tree: Path, capsys: pytest.CaptureFixture[str]) -> None:
    with (tree / FRAME_PROTO).open("a", encoding="utf-8") as f:
        f.write("\nmessage Broken {\n")
    code, output = _validate(tree, capsys)
    assert code == 1
    assert "contracts/proto: protoc failed" in output


def test_stale_test_vectors_are_reported(tree: Path, capsys: pytest.CaptureFixture[str]) -> None:
    path = tree / "contracts/testvectors/oidc-nonce/nonce.json"
    path.write_text(path.read_text(encoding="utf-8").replace('"', "'", 1) + "\n", encoding="utf-8")
    code, output = _validate(tree, capsys)
    assert code == 1
    assert "contracts/testvectors/oidc-nonce/nonce.json: out of date" in output


def test_work_package_generators_are_picked_up(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    import generate  # tools/testvectors is on sys.path once contracts is imported

    for name, table in (("wp97", "{'wp97/a.json': make}"), ("wp98", "{'wp98/b.json': make}")):
        (tmp_path / name).mkdir()
        (tmp_path / name / "__init__.py").write_text("", encoding="utf-8")
        (tmp_path / name / "generators.py").write_text(
            f"def make():\n    return {{'from': '{name}'}}\n\nGENERATORS = {table}\n", encoding="utf-8"
        )
    monkeypatch.syspath_prepend(str(tmp_path))
    try:
        found = generate.work_package_generators(tmp_path)
        assert list(found) == ["wp97/a.json", "wp98/b.json"]
        assert found["wp98/b.json"]() == {"from": "wp98"}

        (tmp_path / "wp99").mkdir()
        (tmp_path / "wp99" / "__init__.py").write_text("", encoding="utf-8")
        (tmp_path / "wp99" / "generators.py").write_text("GENERATORS = {'wp97/a.json': dict}\n", encoding="utf-8")
        with pytest.raises(ValueError, match="generated twice"):
            generate.work_package_generators(tmp_path)
    finally:
        for name in [m for m in sys.modules if m.split(".")[0] in {"wp97", "wp98", "wp99"}]:
            del sys.modules[name]


def test_work_package_generators_may_import_helpers_while_generate_runs_as_a_script(
    tmp_path: Path,
) -> None:
    # generate.py collects the work packages' GENERATORS only when it needs them,
    # so a generators.py that imports vector_file from it gets no circular import.
    scripts = tmp_path / "tools" / "testvectors"
    (scripts / "wp97").mkdir(parents=True)
    for name in ("generate.py", "usir_ref.py"):
        shutil.copy(ROOT / "tools" / "testvectors" / name, scripts / name)
    (scripts / "wp97" / "generators.py").write_text(
        "from generate import vector_file\n\n\n"
        "def make():\n"
        "    return vector_file('demo', 'none', 'only a test', cases=[])\n\n\n"
        "GENERATORS = {'wp97/demo.json': make}\n",
        encoding="utf-8",
    )
    script = str(scripts / "generate.py")
    wrote = subprocess.run([sys.executable, script], capture_output=True, text=True)
    assert wrote.returncode == 0, wrote.stderr
    demo_file = tmp_path / "contracts" / "testvectors" / "wp97" / "demo.json"
    demo = json.loads(demo_file.read_text(encoding="utf-8"))
    assert (demo["generated_by"], demo["name"]) == ("tools/testvectors/generate.py", "demo")
    checked = subprocess.run([sys.executable, script, "--check"], capture_output=True, text=True)
    assert checked.returncode == 0, checked.stdout + checked.stderr
    assert "up to date (7 files)" in checked.stdout


def test_contract_files_exclude_readmes_and_the_changelog() -> None:
    assert contracts.is_contract_file(COMMUNITY)
    assert contracts.is_contract_file("contracts/constants.yaml")
    assert not contracts.is_contract_file("contracts/CHANGELOG.md")
    assert not contracts.is_contract_file("contracts/events/README.md")
    assert not contracts.is_contract_file("contracts/README.md")
    assert not contracts.is_contract_file("docs/contracts/x.md")


# ---------------------------------------------------------------------------
# changelog and notify, on a throwaway git repository

CHANGELOG = """\
# 接口约定的改动记录

| 日期 | 约定 | 改动 | 影响的使用方 | PR |
| --- | --- | --- | --- | --- |
| 2026-12-16 | 全局常量 | 初版 | 全部 | 仓库骨架 |
"""
DM_EVENT = "contracts/events/dm/org.usir.dm.schema.json"


def _git(repo: Path, *argv: str) -> str:
    return subprocess.run(
        ["git", *argv], cwd=repo, check=True, capture_output=True, text=True
    ).stdout.strip()


def _commit(repo: Path, message: str, files: dict[str, str]) -> str:
    for rel, text in files.items():
        path = repo / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")
    _git(repo, "add", "-A")
    _git(repo, "commit", "-q", "-m", message)
    return _git(repo, "rev-parse", "HEAD")


@pytest.fixture
def repo(tmp_path: Path) -> Path:
    repo = tmp_path / "repo"
    repo.mkdir()
    _git(repo, "init", "-q", "-b", "main")
    _git(repo, "config", "user.name", "ci")
    _git(repo, "config", "user.email", "ci@example.invalid")
    _git(repo, "config", "commit.gpgsign", "false")
    _commit(
        repo,
        "base",
        {
            "OWNERS.yaml": (ROOT / "OWNERS.yaml").read_text(encoding="utf-8"),
            "contracts/CHANGELOG.md": CHANGELOG,
            DM_EVENT: "{}\n",
            "contracts/events/README.md": "events\n",
        },
    )
    return repo


def _row(text: str) -> str:
    return CHANGELOG.replace("| 2026-12-16 | 全局常量", f"{text}\n| 2026-12-16 | 全局常量")


def test_changelog_requires_a_row_for_contract_changes(
    repo: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    base = _git(repo, "rev-parse", "HEAD")
    head = _commit(repo, "change dm", {DM_EVENT: '{"title": "x"}\n'})
    assert contracts.main(["--root", str(repo), "changelog", "--base", base, "--head", head]) == 1
    assert DM_EVENT in capsys.readouterr().err

    head = _commit(
        repo,
        "log it",
        {"contracts/CHANGELOG.md": _row("| 2026-12-17 | C4 私聊 | 改标题 | WP1、WP3、WP8 | #9 |")},
    )
    assert contracts.main(["--root", str(repo), "changelog", "--base", base, "--head", head]) == 0
    assert "1 CHANGELOG row(s) added" in capsys.readouterr().out


def test_changelog_ignores_readmes_and_a_new_table_header(
    repo: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    base = _git(repo, "rev-parse", "HEAD")
    head = _commit(repo, "docs", {"contracts/events/README.md": "events, explained\n"})
    assert contracts.main(["--root", str(repo), "changelog", "--base", base, "--head", head]) == 0
    assert "no contract file changed" in capsys.readouterr().out

    head = _commit(
        repo,
        "header only",
        {DM_EVENT: "{}\n\n", "contracts/CHANGELOG.md": CHANGELOG + "\n| 日期 | x |\n| --- | --- |\n"},
    )
    assert contracts.main(["--root", str(repo), "changelog", "--base", base, "--head", head]) == 1


def test_rows_of_different_work_packages_do_not_collide(repo: Path) -> None:
    """The real file has one table per work package, so that PRs open at the same
    time merge in any order: a row at the top of each table, every one on a branch of
    its own, and all of them merge without a conflict."""
    text = (ROOT / contracts.CHANGELOG).read_text(encoding="utf-8")
    base = _commit(repo, "the real file", {contracts.CHANGELOG: text})
    separator = "| --- | --- | --- | --- | --- |\n"
    rows, heads = [], []
    for n in range(11):
        section = text.index(f"\n## WP{n}\n") + 1
        top = text.index(separator, section) + len(separator)
        assert "\n## " not in text[section:top], f"WP{n} has no table"
        rows.append(f"| 2026-12-23 | C3 | wp{n} | WP7 | #{n} |")
        _git(repo, "checkout", "-q", "--detach", base)
        changed = f"{text[:top]}{rows[-1]}\n{text[top:]}"
        heads.append(_commit(repo, f"wp{n}", {contracts.CHANGELOG: changed}))
    _git(repo, "checkout", "-q", "--detach", base)
    for head in heads:
        _git(repo, "merge", "-q", "--no-edit", head)
    assert contracts.changelog_rows_added(base, "HEAD", repo) == rows


def test_notices_go_to_consumers_but_not_the_owner() -> None:
    own = owners_mod.load_owners(ROOT / "OWNERS.yaml")
    notices = contracts.plan_notices(
        [
            COMMUNITY,
            "contracts/events/report/org.usir.report.schema.json",
            "contracts/events/README.md",
            "contracts/CHANGELOG.md",
        ],
        own,
    )
    by_consumer = {n.consumer: [path for path, _ in n.files] for n in notices}
    assert list(by_consumer) == ["wp3", "wp6", "wp8", "wp10"]  # numeric order, owner wp2 left out
    assert by_consumer["wp6"] == [COMMUNITY]  # wp6 defines the report event itself
    assert by_consumer["wp10"] == [COMMUNITY, "contracts/events/report/org.usir.report.schema.json"]
    owners_of = {path: owner for n in notices for path, owner in n.files}
    assert owners_of[COMMUNITY] == "wp2"


def test_notify_prints_one_issue_per_consumer(repo: Path, capsys: pytest.CaptureFixture[str]) -> None:
    base = _git(repo, "rev-parse", "HEAD")
    head = _commit(
        repo,
        "feat(wp5): 私聊事件加字段",
        {
            DM_EVENT: '{"title": "x"}\n',
            "contracts/CHANGELOG.md": _row("| 2026-12-17 | C4 私聊 | 加字段 | WP1、WP3、WP8 | #9 |"),
        },
    )
    assert contracts.main(["--root", str(repo), "notify", "--base", base, "--head", head]) == 0
    out = capsys.readouterr().out
    consumers = owners_mod.load_owners(ROOT / "OWNERS.yaml").consumers_of(DM_EVENT)
    assert consumers
    for consumer in consumers:
        assert f"would create issue for {consumer}: 接口约定变更：feat(wp5): 私聊事件加字段" in out
    assert "would create issue for wp5" not in out
    assert f"- `{DM_EVENT}`（定义方 wp5）" in out
    assert "| 2026-12-17 | C4 私聊 | 加字段 | WP1、WP3、WP8 | #9 |" in out


def test_notify_creates_issues_through_the_github_api(
    repo: Path, capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    base = _git(repo, "rev-parse", "HEAD")
    head = _commit(repo, "feat(wp5): 改私聊事件", {DM_EVENT: '{"title": "y"}\n'})
    calls: list[list[str]] = []
    real_run = subprocess.run

    def fake_run(cmd, *args, **kwargs):
        if cmd[0] == "gh":
            calls.append(cmd)
            return subprocess.CompletedProcess(cmd, 0, "", "")
        return real_run(cmd, *args, **kwargs)

    monkeypatch.setattr(subprocess, "run", fake_run)
    argv = ["--root", str(repo), "notify", "--base", base, "--head", head, "--repo", "o/r", "--create"]
    assert contracts.main(argv) == 0
    consumers = owners_mod.load_owners(ROOT / "OWNERS.yaml").consumers_of(DM_EVENT)
    assert len(calls) == len(consumers)
    for cmd, consumer in zip(calls, consumers, strict=True):
        assert cmd[:3] == ["gh", "api", "repos/o/r/issues"]
        assert "labels[]=contracts" in cmd
        assert f"labels[]={consumer}" in cmd
        body = next(a for a in cmd if a.startswith("body="))
        assert f"https://github.com/o/r/commit/{head}" in body


def test_an_issue_is_opened_once_when_answers_get_lost(
    repo: Path, capsys: pytest.CaptureFixture[str], monkeypatch: pytest.MonkeyPatch
) -> None:
    base = _git(repo, "rev-parse", "HEAD")
    head = _commit(repo, "feat(wp5): 改私聊事件", {DM_EVENT: '{"title": "y"}\n'})
    lost, refused, never, *others = owners_mod.load_owners(ROOT / "OWNERS.yaml").consumers_of(DM_EVENT)
    opened: list[tuple[str, str]] = []
    attempts: list[str] = []
    real_run = subprocess.run

    def fake_run(cmd, *args, **kwargs):
        if cmd[0] != "gh":
            return real_run(cmd, *args, **kwargs)
        if "--jq" in cmd:
            there = [title for who, title in opened if f"labels=contracts,{who}&" in cmd[2]]
            return subprocess.CompletedProcess(cmd, 0, "\n".join(["接口约定变更：another one", *there]), "")
        who = cmd[-1].removeprefix("labels[]=")
        title = next(a for a in cmd if a.startswith("title=")).removeprefix("title=")
        attempts.append(who)
        is_refused = who == never or (who == refused and attempts.count(who) < 3)
        if not is_refused:
            opened.append((who, title))
        return subprocess.CompletedProcess(cmd, int(is_refused or who == lost), "", "")

    monkeypatch.setattr(subprocess, "run", fake_run)
    monkeypatch.setattr(contracts.time, "sleep", lambda seconds: None)
    argv = ["--root", str(repo), "notify", "--base", base, "--head", head, "--repo", "o/r", "--create"]
    assert contracts.main(argv) == 1
    assert capsys.readouterr().err == f"error: no issue for {never}\n"
    assert [who for who, _ in opened] == [lost, refused, *others]
    assert attempts == [lost, *[refused] * 3, *[never] * 3, *others]


def test_notify_skips_when_the_commit_says_so(repo: Path, capsys: pytest.CaptureFixture[str]) -> None:
    base = _git(repo, "rev-parse", "HEAD")
    head = _commit(repo, "feat(wp0): 初版\n\nContracts-Notify: skip", {DM_EVENT: '{"title": "z"}\n'})
    assert contracts.main(["--root", str(repo), "notify", "--base", base, "--head", head]) == 0
    out = capsys.readouterr().out
    assert "Contracts-Notify: skip" in out
    assert "would create issue" not in out


def test_create_needs_a_repository() -> None:
    with pytest.raises(SystemExit):
        contracts.main(["notify", "--base", "a", "--head", "b", "--create"])
