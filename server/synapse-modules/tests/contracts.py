# SPDX-License-Identifier: AGPL-3.0-only
"""The HTTP contracts of the module, and its answers held against them.

The tests of the login, the relay, the development login and the directory send their
requests through ``dispatch``, and those of the communities and their files let ``check``
see every answer: whatever a test makes the module answer, the contract has to say too.
"""

from __future__ import annotations

import json
from collections.abc import Iterator
from dataclasses import dataclass, field
from functools import cache
from pathlib import Path
from typing import Any
from urllib.parse import quote

import yaml
from jsonschema import Draft202012Validator
from referencing import Registry, Resource
from referencing.jsonschema import DRAFT202012
from synapse.api.errors import Codes, SynapseError

from usir_synapse.common.error_codes import USIR_SERVICE_UNAVAILABLE
from usir_synapse.common.router import Group, Router
from usir_synapse.common.testing import FakeRequest, resolve

CONTRACTS = Path(__file__).resolve().parents[3] / "contracts"
FILES = (
    "client-auth.yaml",
    "admin-auth.yaml",
    "dev.yaml",
    "client-community.yaml",
    "public-community.yaml",
    "client-governance.yaml",
    "public-governance.yaml",
    "admin-governance.yaml",
)
#: What the contracts refer to besides.
SHARED = ("common.yaml", "directory.yaml")
METHODS = ("get", "put", "post", "patch", "delete")
BASE = "https://contracts.invalid/"


@dataclass(frozen=True)
class Operation:
    #: The work package that the contract is of.
    owner: str
    name: str
    method: str
    path: str
    #: Who may call it: the security scheme of common.yaml, "" for everyone.
    login: str
    in_path: tuple[str, ...]
    in_query: tuple[str, ...]
    has_body: bool
    #: Status -> what checks the body of such an answer.
    answers: dict[int, Draft202012Validator] = field(repr=False, compare=False, hash=False)
    #: The USIR_ codes of its refusals.
    errors: frozenset[str] = field(repr=False)

    @property
    def group(self) -> Group:
        return next(group for group in Group if self.path.startswith(group.value + "/"))

    def matches(self, method: str, path: str) -> bool:
        mine, theirs = self.path.split("/"), path.split("/")
        return (
            self.method == method
            and len(mine) == len(theirs)
            and all(a == b or a.startswith("{") for a, b in zip(mine, theirs, strict=True))
        )


def _operations() -> Iterator[Operation]:
    files = {
        path.name: yaml.safe_load(path.read_text(encoding="utf-8"))
        for path in (CONTRACTS / "http" / name for name in (*FILES, *SHARED))
    }
    defs = json.loads((CONTRACTS / "events" / "defs.schema.json").read_text(encoding="utf-8"))
    registry: Registry = Registry().with_resources(
        (BASE + uri, Resource.from_contents(contents, default_specification=DRAFT202012))
        for uri, contents in (
            ("events/defs.schema.json", defs),
            *((f"http/{name}", contents) for name, contents in files.items()),
        )
    )

    def find(uri: str, given: dict[str, Any]) -> tuple[str, dict[str, Any]]:
        """What ``given``, which stands at ``uri``, refers to, and where that stands."""
        while "$ref" in given:
            file, pointer = given["$ref"].split("#")
            name = file or uri.split("#")[0]
            uri, given = f"{name}#{pointer}", files[name]
            for part in pointer.strip("/").split("/"):
                given = given[part]
        return uri, given

    def validator(uri: str, answer: dict[str, Any]) -> Draft202012Validator:
        uri, _ = find(uri, answer)
        schema = f"{BASE}http/{uri}/content/application~1json/schema"
        return Draft202012Validator({"$ref": schema}, registry=registry)

    for name in FILES:
        for path, item in files[name]["paths"].items():
            for method in METHODS:
                if method not in item:
                    continue
                op = item[method]
                here = f"{name}#/paths/{quote(path.replace('/', '~1'), safe='~')}/{method}"
                given = [find(here, p)[1] for p in op.get("parameters", [])]
                login = op.get("security", files[name].get("security", ()))
                yield Operation(
                    owner=files[name]["info"]["x-usir-owner"],
                    name=op["operationId"],
                    method=method.upper(),
                    path=path,
                    login=next((scheme for way in login for scheme in way), ""),
                    in_path=tuple(p["name"] for p in given if p["in"] == "path"),
                    in_query=tuple(p["name"] for p in given if p["in"] == "query"),
                    has_body="requestBody" in op,
                    answers={
                        int(status): validator(f"{here}/responses/{status}", answer)
                        for status, answer in op["responses"].items()
                    },
                    errors=frozenset(op.get("x-usir-errors", ())),
                )


@cache
def operations() -> tuple[Operation, ...]:
    return tuple(_operations())


def dispatch(router: Router, group: Group, request: FakeRequest) -> tuple[int, dict[str, Any]]:
    """``Router.dispatch``. The operation in the contract lists the status and the USIR_
    code of the answer and describes its body."""
    method, path = request.method.decode(), request.path.decode()
    try:
        status, answer = resolve(router.dispatch(group, request))  # type: ignore[arg-type]
    except SynapseError as e:
        check(method, path, e.code, e.error_dict(None))
        raise
    check(method, path, status, answer)
    return status, answer


def check(method: str, path: str, status: int, answer: dict[str, Any]) -> None:
    operation = next((op for op in operations() if op.matches(method, path)), None)
    code = answer.get("errcode", "")
    if isinstance(code, Codes):
        code = code.value
        answer = {**answer, "errcode": code}
    # In no contract: paths that do not exist, a module that could not start, and what
    # Synapse answers when it breaks.
    if operation is None or code == USIR_SERVICE_UNAVAILABLE or status == 500:
        return
    said = f"{operation.name}: {status} {code}"
    assert status in operation.answers, f"{said} is not in the contract"
    assert not code.startswith("USIR_") or code in operation.errors, f"{said}: unlisted code"
    errors = [e.message for e in operation.answers[status].iter_errors(answer)]
    assert not errors, f"{said}: {errors}"
