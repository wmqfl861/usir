#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Checks of the interface contracts in contracts/.

Subcommands::

    contracts.py validate                       every static check (CI and local)
    contracts.py changelog --base SHA --head SHA
                                                a PR that changes a contract adds a
                                                line to contracts/CHANGELOG.md
    contracts.py notify --base SHA --head SHA [--repo OWNER/NAME] [--create]
                                                after a merge to main: one issue per
                                                user (consumer) of the changed contracts

The rules are described in contracts/README.md and CONTRIBUTING.md.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path
from typing import Any

TOOLS = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(TOOLS / "ci"))
sys.path.insert(0, str(TOOLS))
sys.path.insert(0, str(TOOLS / "testvectors"))

import gitdiff  # noqa: E402
import owners as owners_mod  # noqa: E402

REPO_ROOT = TOOLS.parent
CONTRACTS = "contracts"
SCHEMA_BASE = "https://schemas.usir.invalid/"
CHANGELOG = "contracts/CHANGELOG.md"
NOTIFY_SKIP = "Contracts-Notify: skip"
EVENT_KINDS = {"state", "room", "to-device", "room-account-data", "field", "pusher"}
HTTP_PREFIXES = {
    "client-": ("/_usir/client/v1/",),
    "public-": ("/_usir/public/v1/",),
    "admin-": ("/_usir/admin/v1/",),
    "dev": ("/_usir/client/v1/auth/dev/",),
    "directory": ("/v1/", "/admin/v1/"),
    "common": (),
}


class Problems:
    def __init__(self) -> None:
        self.items: list[str] = []

    def add(self, path: str, message: str) -> None:
        self.items.append(f"{path}: {message}")


def _rel(root: Path, path: Path) -> str:
    return path.relative_to(root).as_posix()


def is_contract_file(path: str) -> bool:
    """Files whose change is a change of an interface contract."""
    if not path.startswith(CONTRACTS + "/"):
        return False
    name = path.rsplit("/", 1)[-1]
    return path != CHANGELOG and name != "README.md"


# ---------------------------------------------------------------------------
# validate


def check_schemas(root: Path, own: owners_mod.Owners, problems: Problems) -> int:
    from jsonschema import Draft202012Validator
    from jsonschema.exceptions import SchemaError
    from referencing import Registry, Resource

    files = sorted((root / CONTRACTS).rglob("*.schema.json"))
    docs: dict[str, tuple[str, dict[str, Any]]] = {}
    for path in files:
        rel = _rel(root, path)
        try:
            doc = json.loads(path.read_text(encoding="utf-8"))
        except json.JSONDecodeError as e:
            problems.add(rel, f"invalid JSON: {e}")
            continue
        expected_id = SCHEMA_BASE + rel.removeprefix(CONTRACTS + "/")
        if doc.get("$id") != expected_id:
            problems.add(rel, f"$id must be {expected_id}")
        if doc.get("$schema") != "https://json-schema.org/draft/2020-12/schema":
            problems.add(rel, "$schema must be draft 2020-12")
        try:
            Draft202012Validator.check_schema(doc)
        except SchemaError as e:
            problems.add(rel, f"not a valid JSON Schema: {e.message}")
            continue
        meta = doc.get("x-usir")
        if not isinstance(meta, dict):
            problems.add(rel, "missing the x-usir annotation")
            continue
        owner = own.owner_of(rel)
        if meta.get("owner") != owner:
            problems.add(rel, f"x-usir.owner is {meta.get('owner')!r}, OWNERS.yaml says {owner}")
        if rel.startswith(CONTRACTS + "/events/") and not rel.endswith("/defs.schema.json"):
            if meta.get("kind") not in EVENT_KINDS:
                problems.add(rel, f"x-usir.kind must be one of {sorted(EVENT_KINDS)}")
            stem = path.name.removesuffix(".schema.json")
            if doc.get("title") != stem:
                problems.add(rel, f"title must be the file's event type {stem!r}")
        docs[expected_id] = (rel, doc)

    registry: Registry = Registry().with_resources(
        (schema_id, Resource.from_contents(doc)) for schema_id, (_, doc) in docs.items()
    )
    for schema_id, (rel, doc) in docs.items():
        if rel.endswith("/defs.schema.json"):
            continue
        examples = doc.get("examples")
        if not isinstance(examples, list) or not examples:
            problems.add(rel, "needs at least one example")
            continue
        _check_examples(rel, "examples", examples, Draft202012Validator(doc, registry=registry), problems)
        # A sealed record also shows its plain text: $defs/plaintext with x-usir.plaintext_examples.
        if "plaintext" in doc.get("$defs", {}):
            plain = doc["x-usir"].get("plaintext_examples")
            if not isinstance(plain, list) or not plain:
                problems.add(rel, "x-usir.plaintext_examples needs at least one example of $defs/plaintext")
                continue
            validator = Draft202012Validator({"$ref": f"{schema_id}#/$defs/plaintext"}, registry=registry)
            _check_examples(rel, "x-usir.plaintext_examples", plain, validator, problems)
    return len(files)


def _check_examples(rel: str, where: str, examples: list[Any], validator: Any, problems: Problems) -> None:
    for index, example in enumerate(examples):
        try:
            errors = sorted(validator.iter_errors(example), key=lambda e: list(e.path))
        except Exception as e:  # unresolvable $ref and similar
            problems.add(rel, f"{where}[{index}]: {type(e).__name__}: {e}")
            continue
        for err in errors[:3]:
            problems.add(rel, f"{where}[{index}] does not validate: {err.message}")


def _iter_operations(spec: dict[str, Any]):
    for path, item in (spec.get("paths") or {}).items():
        for method in ("get", "put", "post", "delete", "patch", "head", "options"):
            if isinstance(item, dict) and method in item:
                yield path, method, item[method]


def check_openapi(root: Path, own: owners_mod.Owners, codes: set[str], problems: Problems) -> int:
    from openapi_spec_validator import validate
    from openapi_spec_validator.readers import read_from_filename

    files = sorted((root / CONTRACTS / "http").glob("*.yaml"))
    operation_ids: dict[str, str] = {}
    for path in files:
        rel = _rel(root, path)
        spec, _ = read_from_filename(str(path))
        try:
            validate(spec, base_uri=path.resolve().as_uri())
        except Exception as e:
            problems.add(rel, f"invalid OpenAPI: {type(e).__name__}: {str(e).splitlines()[0][:300]}")
            continue
        info = spec.get("info", {})
        owner = own.owner_of(rel)
        if info.get("x-usir-owner") != owner:
            problems.add(rel, f"info.x-usir-owner is {info.get('x-usir-owner')!r}, OWNERS.yaml says {owner}")
        if "x-usir-status" not in info:
            problems.add(rel, "info.x-usir-status is missing (draft or frozen)")
        prefixes = next((v for k, v in HTTP_PREFIXES.items() if path.stem.startswith(k)), None)
        if prefixes is None:
            problems.add(rel, f"file name must start with one of {sorted(HTTP_PREFIXES)}")
            prefixes = ()
        for api_path, method, op in _iter_operations(spec):
            where = f"{method.upper()} {api_path}"
            if prefixes and not api_path.startswith(prefixes):
                problems.add(rel, f"{where}: path must start with {' or '.join(prefixes)}")
            op_id = op.get("operationId")
            if not op_id:
                problems.add(rel, f"{where}: operationId is missing")
            elif op_id in operation_ids:
                problems.add(rel, f"{where}: operationId {op_id} also used in {operation_ids[op_id]}")
            else:
                operation_ids[op_id] = rel
            for code in op.get("x-usir-errors", []):
                if code not in codes:
                    problems.add(rel, f"{where}: error code {code} is not registered in contracts/errors/")
    return len(files)


def check_errors(root: Path, own: owners_mod.Owners, problems: Problems) -> set[str]:
    import gen_constants

    try:
        errors = gen_constants.load_errors(root / gen_constants.ERRORS_DIR)
    except gen_constants.ConstantsError as e:
        problems.add("contracts/errors", str(e))
        return set()
    for err in errors:
        rel = f"{gen_constants.ERRORS_DIR.as_posix()}/{err.domain}.yaml"
        owner = own.owner_of(rel)
        if err.owner != owner:
            problems.add(rel, f"owner is {err.owner}, OWNERS.yaml says {owner}")
            break
    return {err.code for err in errors}


def check_proto(root: Path, problems: Problems) -> int:
    proto_root = root / CONTRACTS / "proto"
    files = sorted(proto_root.rglob("*.proto"))
    for path in files:
        rel = _rel(root, path)
        package = re.search(r"^package\s+([\w.]+);", path.read_text(encoding="utf-8"), re.MULTILINE)
        expected = ".".join(path.relative_to(proto_root).parent.parts)
        if not package or package.group(1) != expected:
            problems.add(rel, f"package must be {expected} (the directory)")
    if files:
        cmd = [sys.executable, "-m", "grpc_tools.protoc", f"--proto_path={proto_root}",
               "--descriptor_set_out=/dev/null", *map(str, files)]
        result = subprocess.run(cmd, capture_output=True, text=True, check=False)
        if result.returncode != 0:
            problems.add("contracts/proto", f"protoc failed: {result.stderr.strip()[:500]}")
    return len(files)


def check_registered(root: Path, own: owners_mod.Owners, problems: Problems) -> None:
    """Every contract file under events/, http/ and errors/ has its own OWNERS.yaml rule."""
    for sub in ("events", "http", "errors"):
        for path in sorted((root / CONTRACTS / sub).rglob("*")):
            rel = _rel(root, path)
            if path.is_file() and is_contract_file(rel) and own.rule_for(rel).pattern == CONTRACTS + "/":
                problems.add(rel, "not registered in OWNERS.yaml (falls back to the contracts/ rule)")


def check_testvectors(root: Path, problems: Problems) -> None:
    import generate

    out = root / CONTRACTS / "testvectors"
    for rel, make in generate.GENERATORS.items():
        path = out / rel
        if not path.exists() or path.read_text(encoding="utf-8") != generate.render(make()):
            problems.add(f"contracts/testvectors/{rel}", "out of date: run python3 tools/testvectors/generate.py")


def cmd_validate(args: argparse.Namespace) -> int:
    root: Path = args.root
    own = owners_mod.parse_owners((root / owners_mod.OWNERS_FILE).read_text(encoding="utf-8"))
    problems = Problems()
    codes = check_errors(root, own, problems)
    n_schemas = check_schemas(root, own, problems)
    n_http = check_openapi(root, own, codes, problems)
    n_proto = check_proto(root, problems)
    check_registered(root, own, problems)
    check_testvectors(root, problems)
    if problems.items:
        for item in problems.items:
            print(f"error: {item}", file=sys.stderr)
        return 1
    print(f"contracts ok: {n_schemas} JSON Schemas, {n_http} OpenAPI files, {len(codes)} error codes, "
          f"{n_proto} proto files, test vectors up to date")
    return 0


# ---------------------------------------------------------------------------
# changelog


def changelog_rows_added(base: str, head: str, cwd: Path) -> list[str]:
    out = subprocess.run(
        ["git", "diff", "--unified=0", f"{base}...{head}", "--", CHANGELOG],
        cwd=cwd, capture_output=True, text=True, check=True,
    ).stdout
    return [line[1:].strip() for line in out.splitlines()
            if line.startswith("+|") and not line.startswith("+| ---") and not line.startswith("+| 日期")]


def cmd_changelog(args: argparse.Namespace) -> int:
    changes = gitdiff.diff(args.base, args.head, repo=args.root)
    touched = sorted({p for c in changes for p in c.paths if is_contract_file(p)})
    if not touched:
        print("no contract file changed")
        return 0
    rows = changelog_rows_added(args.base, args.head, args.root)
    if rows:
        print(f"{len(touched)} contract file(s) changed, {len(rows)} CHANGELOG row(s) added")
        return 0
    print("error: this PR changes interface contracts but adds no row to contracts/CHANGELOG.md:", file=sys.stderr)
    for p in touched:
        print(f"  {p}", file=sys.stderr)
    return 1


# ---------------------------------------------------------------------------
# notify


@dataclass
class Notice:
    consumer: str
    files: list[tuple[str, str]]  # (path, owner)


def plan_notices(paths: list[str], own: owners_mod.Owners) -> list[Notice]:
    by_consumer: dict[str, list[tuple[str, str]]] = defaultdict(list)
    for path in sorted(set(paths)):
        if not is_contract_file(path):
            continue
        owner = own.owner_of(path)
        for consumer in own.consumers_of(path):
            if consumer != owner:
                by_consumer[consumer].append((path, owner))
    return [Notice(c, files) for c, files in sorted(by_consumer.items(), key=lambda kv: int(kv[0][2:]))]


def git_out(cwd: Path, *argv: str) -> str:
    return subprocess.run(["git", *argv], cwd=cwd, capture_output=True, text=True, check=True).stdout


def issue_body(notice: Notice, subject: str, repo: str | None, head: str, rows: list[str]) -> str:
    link = f"https://github.com/{repo}/commit/{head}" if repo else head
    lines = [
        f"主干上的提交 {link} 改动了 {notice.consumer} 使用的接口约定。请对照改动检查本工作包的实现和测试，处理完关闭这条 issue。",
        "",
        f"提交说明：{subject}",
        "",
        "改动的约定文件：",
        "",
    ]
    lines += [f"- `{path}`（定义方 {owner}）" for path, owner in notice.files]
    if rows:
        lines += ["", "`contracts/CHANGELOG.md` 新增的记录：", "", *rows]
    lines += ["", "这条 issue 由 `tools/ci/contracts.py notify` 按 `OWNERS.yaml` 里的使用方自动创建。"]
    return "\n".join(lines)


def cmd_notify(args: argparse.Namespace) -> int:
    root: Path = args.root
    message = git_out(root, "log", "-1", "--format=%B", args.head)
    if NOTIFY_SKIP in message:
        print(f"commit message contains '{NOTIFY_SKIP}': no issues")
        return 0
    subject = message.splitlines()[0] if message else args.head
    changes = gitdiff.diff(args.base, args.head, repo=root)
    paths = [p for c in changes for p in c.paths]
    own = owners_mod.parse_owners(gitdiff.read_file_at(args.head, owners_mod.OWNERS_FILE, repo=root) or "")
    notices = plan_notices(paths, own)
    if not notices:
        print("no consumer to notify")
        return 0
    rows = changelog_rows_added(args.base, args.head, root)
    for notice in notices:
        title = f"接口约定变更：{subject}"[:200]
        body = issue_body(notice, subject, args.repo, args.head, rows)
        if not args.create:
            print(f"--- would create issue for {notice.consumer}: {title}\n{body}\n")
            continue
        cmd = ["gh", "api", f"repos/{args.repo}/issues", "-f", f"title={title}", "-f", f"body={body}",
               "-f", "labels[]=contracts", "-f", f"labels[]={notice.consumer}"]
        subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL)
        print(f"created issue for {notice.consumer}")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", type=Path, default=REPO_ROOT, help=argparse.SUPPRESS)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("validate", help="run every static check")
    p = sub.add_parser("changelog", help="CHANGELOG row present when contracts change")
    p.add_argument("--base", required=True)
    p.add_argument("--head", required=True)
    p = sub.add_parser("notify", help="open one issue per consumer of changed contracts")
    p.add_argument("--base", required=True)
    p.add_argument("--head", required=True)
    p.add_argument("--repo", help="OWNER/NAME, needed with --create")
    p.add_argument("--create", action="store_true", help="create the issues (default: print them)")
    args = parser.parse_args(argv)
    if args.command == "validate":
        return cmd_validate(args)
    if args.command == "changelog":
        return cmd_changelog(args)
    if args.create and not args.repo:
        parser.error("--create needs --repo")
    return cmd_notify(args)


if __name__ == "__main__":
    sys.exit(main())
