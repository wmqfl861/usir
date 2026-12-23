# SPDX-License-Identifier: AGPL-3.0-only
"""tools/ci/upstreams.py. The versions, advisories and lines of release notes are what
the authors published until 2026-12-23."""

from __future__ import annotations

import json
from typing import Any

import pytest
import upstreams
from changes import load_config, select
from upstreams import NOT_ASKED, SECURITY_RE, UPSTREAMS, Pin, UpstreamError, covers, pins, versions

DIGEST = "@sha256:" + "0" * 64


def test_every_image_that_the_repository_pins_is_known() -> None:
    pinned = upstreams.repository_pins()
    # And nothing in the table is left over from an image that is gone.
    assert {pin.image for pin in pinned} == set(UPSTREAMS)
    (postgres,) = [pin for pin in pinned if pin.image == "postgres"]
    assert postgres.files == (
        ".github/workflows/directory.yml",
        "server/deploy/compose.yaml",
        "server/deploy/dev/compose.yaml",
    )
    assert upstreams.main([]) == 0
    # CI runs this test when one of the files changes, and when there is a new one.
    config = load_config()
    for path in [*(path for pin in pinned for path in pin.files), "server/new/Dockerfile", "web/compose.yaml"]:
        assert "tools" in select(config, [path]), path


def test_pins_are_read_from_compose_files_and_dockerfiles() -> None:
    compose = f"""
x-db:
  image: &postgres postgres:18.7-alpine{DIGEST}
services:
  hs1:
    image: matrixdotorg/synapse:v1.167.0{DIGEST}
  mail:
    image: axllent/mailpit:v1.35.1{DIGEST}
  ours:
    image: ${{USIR_SYNAPSE_IMAGE:?run install.sh}}
"""
    dockerfile = f"FROM rust:1.97.0-slim-trixie{DIGEST} AS build\nFROM matrixdotorg/synapse:v1.167.1{DIGEST}\n"
    workflow = f"        image: mirror.gcr.io/library/postgres:18.7-alpine{DIGEST}\n"
    assert pins([("a.yaml", compose), ("Dockerfile", dockerfile), ("ci.yml", workflow)]) == [
        # Two versions at the same time: both are asked about.
        Pin("matrixdotorg/synapse", "1.167.0", ("a.yaml",)),
        Pin("matrixdotorg/synapse", "1.167.1", ("Dockerfile",)),
        Pin("postgres", "18.7", ("a.yaml", "ci.yml")),
    ]


def test_a_new_image_has_to_be_added_to_the_tool() -> None:
    with pytest.raises(UpstreamError, match="who publishes the security updates of livekit/livekit-server"):
        pins([("compose.yaml", f"    image: livekit/livekit-server:v1.9.1{DIGEST}\n")])
    # A tag that moves does not say what is running.
    with pytest.raises(UpstreamError, match="postgres:18-alpine does not say which release it is"):
        pins([("compose.yaml", f"    image: postgres:18-alpine{DIGEST}\n")])
    assert not set(UPSTREAMS) & set(NOT_ASKED)


def test_versions_are_compared_as_numbers() -> None:
    (rc, final, tenth, long, short) = versions("1.113.0rc1 1.113.0 v1.113.10 4.5.1.3 [v.2.11.5]")
    assert rc < final < tenth
    assert long == (4, 5, 1, 3, 1)
    assert short == (2, 11, 5, 0, 1)
    assert versions("9.2.2-alpine") == versions("9.2.2")
    assert versions("9.2.0-rc2") < versions("9.2.0")
    assert versions("commit `ba571ad`, 2026-03-17") == []


@pytest.mark.parametrize(
    ("affected", "patched", "covered", "not_covered"),
    [
        # Synapse
        ("< 1.167.1", "1.167.1", ["1.167.0", "1.99.0"], ["1.167.1", "1.168.0"]),
        (">= 1.100.0, < 1.167.1", "1.167.1", ["1.100.0", "1.167.0"], ["1.99.0", "1.167.1"]),
        ("<1.138.3, =1.139.0", "1.139.1, 1.139.2, 1.138.3, 1.138.4", ["1.138.2", "1.139.0"], ["1.138.4", "1.139.1"]),
        # Caddy
        ("<= 2.11.7", "2.11.8", ["2.11.7"], ["2.11.8", "2.11.9"]),
        ("< v2.11.5", "v.2.11.5", ["2.11.4"], ["2.11.5"]),
        ("v2.4.0 and later", "v2.11.3", ["2.11.2"], ["2.11.9"]),
        ("<=2.11.2", "", ["2.11.2", "2.10.2"], ["2.11.3"]),
        ("(confirmed on main @ e0f8d9b2047af417d8faf354b675941f3dac9891)", "v2.11.0", ["2.10.2"], ["2.11.0"]),
        # coturn
        (" `<= 4.14.0` (current `master`)", "4.15.0", ["4.14.0"], ["4.15.0", "4.19.2"]),
        ("All versions with hiredis integration", "4.13.0", ["4.12.0"], ["4.13.0"]),
        # Valkey: a range for each branch, and "9.2.0-rc2" for what 9.2.2 fixed.
        ("<= 9.1.3, <= 9.0.7", "9.2.0, 9.1.4, 9.0.8", ["9.1.3", "9.0.7", "8.0.0"], ["9.1.4", "9.0.8", "9.2.2"]),
        ("7.2.10 and below, 8.0.5 and below", "7.2.11 and above, 8.0.6 and above", ["8.0.5"], ["7.2.11", "8.1.0"]),
        (">= 9.0.0, <= 9.2.0-rc2", "-", ["9.0.0", "9.1.9", "9.2.0-rc1"], ["8.1.0", "9.2.0"]),
        ("=>9.0.0, <= 9.0.2", "9.0.3", ["9.0.0"], ["8.1.0", "9.0.3"]),
    ],
)
def test_the_versions_of_an_advisory(affected: str, patched: str, covered: list[str], not_covered: list[str]) -> None:
    entry = {"vulnerable_version_range": affected, "patched_versions": patched}
    for number in covered:
        assert covers(entry, versions(number)[0]) is True, number
    for number in not_covered:
        assert covers(entry, versions(number)[0]) is False, number


@pytest.mark.parametrize("text", ["4.8.0", ">4.6.2r5", "All versions", "", None])
def test_an_advisory_that_does_not_say_counts_when_it_is_younger(text: str | None) -> None:
    entry = {"vulnerable_version_range": text, "patched_versions": None}
    pinned = versions("4.19.2")[0]
    assert covers(entry, pinned) is None
    for vulnerabilities in ([entry], [], None):
        advisory = {"vulnerabilities": vulnerabilities, "published_at": "2026-12-01T00:00:00Z"}
        assert upstreams.affected(advisory, pinned, "2026-11-18T23:23:39Z")
        assert not upstreams.affected(advisory, pinned, "2026-12-02T00:00:00Z")


@pytest.mark.parametrize(
    "line",
    [
        "This security release addresses several vulnerabilities.",
        "Upgrade urgency SECURITY: This release includes security fixes we recommend you apply as soon as possible.",
        "Upgrade urgency SECURITY: …",
        "* Security fixes",
        "## Security",
        "- Security",
        "**Security patches:**",
        "* 9fc55a97 go.mod: CVE-2023-45142 Update opentelemetry (#5908)",
        "* Patch for GHSA-vcc4-2c75-vc9v by @jmrcsnchz",
        "* fastcgi: fix HTTPoxy vulnerability by @bzyy1024",
    ],
)
def test_notes_that_speak_of_a_security_fix(line: str) -> None:
    assert SECURITY_RE.search(f"## Changes\n\n{line}\n")


@pytest.mark.parametrize(
    "line",
    [
        '* chore: add missing "is" in SECURITY.md by @AliMickey',
        "* chore: apply security best practices for CI by @mohammed90",
        "* browse: add Content-Security-Policy w/ nonce by @steffenbusch",
        "- headers you set yourself (like `Strict-Transport-Security`) are no longer lost",
        "The privacy and security benefits added in new Go versions (such as post-quantum",
    ],
)
def test_notes_that_only_mention_the_word(line: str) -> None:
    assert not SECURITY_RE.search(f"## Changes\n\n{line}\n")


def release(tag: str, date: str, body: str = "", **other: Any) -> dict[str, Any]:
    published = f"{date}T08:00:00Z"
    return {"tag_name": tag, "published_at": published, "body": body, "prerelease": False, "draft": False, **other}


def advisory(name: str, severity: str, affected: str, patched: str, date: str = "2026-12-17") -> dict[str, Any]:
    return {
        "ghsa_id": name,
        "severity": severity,
        "published_at": f"{date}T19:06:50Z",
        "withdrawn_at": None,
        "summary": "Hello @everyone [x](https://example.org)",
        "vulnerabilities": [{"vulnerable_version_range": affected, "patched_versions": patched}],
    }


SYNAPSE = {
    "repos/element-hq/synapse/releases?per_page=100": [
        release("v1.168.0rc1", "2026-12-22", "security fixes", prerelease=True),
        release("v1.167.1", "2026-12-17", "This security release addresses several vulnerabilities."),
        release("v1.167.0", "2026-12-08"),
        release("v1.157.2", "2026-07-28", "## Security Fixes"),
    ],
    "repos/element-hq/synapse/security-advisories?state=published&per_page=100": [
        advisory("GHSA-8rmq-64fp-85fp", "critical", ">= 1.100.0, < 1.167.1", "1.167.1"),
        advisory("GHSA-g6m5-2jr6-xcjx", "medium", ">= 1.11.1, < 1.167.1", "1.167.1"),
        advisory("GHSA-6wjm-9p2x-gvpm", "high", "< 1.157.2", "1.157.2", "2026-07-28"),
    ],
}
SYNAPSE_PIN = Pin("matrixdotorg/synapse", "1.167.0", ("server/deploy/dev/compose.yaml", "server/deploy/synapse/Dockerfile"))


def test_synapse_1_167_0_a_day_after_its_update() -> None:
    result = upstreams.check(SYNAPSE_PIN, SYNAPSE.__getitem__)
    assert [f.name for f in result.updates] == ["1.167.1"]
    assert [f.name for f in result.advisories] == ["GHSA-8rmq-64fp-85fp", "GHSA-g6m5-2jr6-xcjx"]
    title, body = upstreams.issue(result, "https://github.com/wmqfl861/usir/actions/runs/1")
    assert title == "上游的安全更新：Synapse 1.167.1（现在用 1.167.0）"
    assert "[1.167.1](https://github.com/element-hq/synapse/releases/tag/v1.167.1)（2026-12-17）" in body
    advisories = "https://github.com/element-hq/synapse/security/advisories/"
    assert f"[GHSA-8rmq-64fp-85fp]({advisories}GHSA-8rmq-64fp-85fp)（严重）" in body
    assert "`server/deploy/synapse/Dockerfile`" in body
    # Nothing that the authors wrote in their own words.
    assert "everyone" not in body

    upgraded = Pin("matrixdotorg/synapse", "1.167.1", SYNAPSE_PIN.files)
    assert upstreams.check(upgraded, SYNAPSE.__getitem__).findings == []


def test_a_fix_that_only_the_notes_or_only_an_advisory_tell_of() -> None:
    pin = Pin("coturn/coturn", "4.19.0", ("server/deploy/compose.yaml",))
    answers: dict[str, Any] = {
        "repos/coturn/coturn/releases?per_page=100": [
            release("docker/4.19.2-r0", "2026-11-19", "security fixes"),
            release("4.19.2", "2026-11-18", "* Fix the build"),
            release("4.19.1", "2026-11-16", "* Security fixes"),
            release("4.19.0", "2026-11-14"),
        ],
        "repos/coturn/coturn/security-advisories?state=published&per_page=100": [],
    }
    result = upstreams.check(pin, answers.__getitem__)
    assert ([f.name for f in result.updates], result.others) == (["4.19.1"], ["4.19.2"])

    answers["repos/coturn/coturn/releases?per_page=100"][2]["body"] = "* Fixes"
    answers["repos/coturn/coturn/security-advisories?state=published&per_page=100"] = [
        advisory("GHSA-847g-qmc6-6m4r", "medium", "<=4.19.0", "4.19.1"),
        advisory("GHSA-f6hc-79w3-p8pq", "unknown", "<=4.19.0", ""),
        {**advisory("GHSA-hpq3-g7x4-h7xx", "low", "<=4.19.0", "4.19.1"), "withdrawn_at": "2026-12-18T00:00:00Z"},
    ]
    result = upstreams.check(pin, answers.__getitem__)
    assert result.updates == []
    title, body = upstreams.issue(result, "")
    assert title == "上游的安全公告：coturn 4.19.0 受影响（GHSA-847g-qmc6-6m4r 等 2 条）"
    assert "GHSA-f6hc-79w3-p8pq)（没有定级）" in body
    assert "GHSA-hpq3-g7x4-h7xx" not in body


def test_a_fix_that_went_into_all_branches_on_the_same_day() -> None:
    notes = "Upgrade urgency SECURITY: This release includes security fixes"
    answers: dict[str, Any] = {
        "repos/valkey-io/valkey/releases?per_page=100": [
            release("9.2.2", "2026-12-09", notes),
            release("9.1.5", "2026-12-09", notes),
            release("9.1.4", "2026-11-18", notes),
        ],
        "repos/valkey-io/valkey/security-advisories?state=published&per_page=100": [],
    }

    def updates(number: str) -> list[str]:
        result = upstreams.check(Pin("valkey/valkey", number, ("compose.yaml",)), answers.__getitem__)
        return [f.name for f in result.updates]

    assert updates("9.1.5") == []
    assert updates("9.1.4") == ["9.2.2", "9.1.5"]
    # In our own branch the next release counts, however soon it comes (Caddy 2.11.8 and 2.11.9).
    answers["repos/valkey-io/valkey/releases?per_page=100"].append(release("9.1.6", "2026-12-09", notes))
    assert updates("9.1.5") == ["9.1.6"]


def test_a_pinned_version_that_the_authors_do_not_know() -> None:
    pin = Pin("matrixdotorg/synapse", "1.166.9", ("compose.yaml",))
    with pytest.raises(UpstreamError, match="element-hq/synapse has no release 1.166.9"):
        upstreams.check(pin, SYNAPSE.__getitem__)


def test_postgresql_has_minor_releases_and_an_end_of_support() -> None:
    pin = Pin("postgres", "18.7", ("server/deploy/compose.yaml",))
    row = {"major": "18", "latestMinor": "7", "relDate": "2026-11-12", "supported": True}
    newest = {"major": "19", "latestMinor": "0", "relDate": "2026-11-19", "supported": True}

    def check(**changes: Any) -> upstreams.Result:
        return upstreams.check(pin, {upstreams.POSTGRES_VERSIONS: [{**row, **changes}, newest]}.__getitem__)

    assert check().findings == []
    (update,) = check(latestMinor="8", relDate="2027-02-11").findings
    assert (update.name, update.note, update.url) == (
        "18.8", "2027-02-11", "https://www.postgresql.org/docs/release/18.8/"
    )  # fmt: skip
    (end,) = check(supported=False).findings
    assert end.note == "不再维护"
    with pytest.raises(UpstreamError, match="has no PostgreSQL 18"):
        upstreams.check(pin, {upstreams.POSTGRES_VERSIONS: [newest]}.__getitem__)


def test_haproxy_has_a_list_of_releases_for_each_branch() -> None:
    pin = Pin("haproxy", "3.4.10", ("server/deploy/compose.yaml",))

    def check(latest: str) -> upstreams.Result:
        releases = {latest: {"file": f"haproxy-{latest}.tar.gz"}, "3.4-dev0": {"file": "devel/haproxy-3.4-dev0.tar.gz"}}
        answer = {"branch": "3.4", "latest_release": latest, "releases": releases}
        return upstreams.check(pin, {"https://www.haproxy.org/download/3.4/src/releases.json": answer}.__getitem__)

    assert check("3.4.10").findings == []
    (update,) = check("3.4.11").findings
    # What is wrong with our version, and another address for each release after it.
    assert (update.name, update.url) == ("3.4.11", "https://www.haproxy.org/bugs/bugs-3.4.10.html#3.4.11")
    title, body = upstreams.issue(check("3.4.12"), "")
    assert title == "上游的安全更新：HAProxy 3.4.12（现在用 3.4.10）"
    assert "[3.4.12](https://www.haproxy.org/bugs/bugs-3.4.10.html#3.4.12)（" in body
    with pytest.raises(UpstreamError, match="does not say which release is the latest"):
        check("[x](https://example.org)")


class Issues:
    """The issues with the label, as GitHub returns them."""

    def __init__(self) -> None:
        self.opened: list[tuple[str, str, list[str]]] = []

    def get(self, what: str) -> Any:
        assert what == "repos/wmqfl861/usir/issues?state=all&labels=security-update&per_page=100"
        return [{"body": None}, *({"body": body} for _, body, _ in self.opened)]

    def report(self, *results: upstreams.Result) -> int:
        before = len(self.opened)
        upstreams.report(
            list(results), "wmqfl861/usir", "https://example.org/run", self.get, lambda *new: self.opened.append(new)
        )
        return len(self.opened) - before


def test_an_issue_is_opened_once_for_what_is_new() -> None:
    issues = Issues()
    nothing = upstreams.Result("Caddy", Pin("caddy", "2.11.9", ("server/deploy/compose.yaml",)))
    assert issues.report(nothing) == 0

    result = upstreams.check(SYNAPSE_PIN, SYNAPSE.__getitem__)
    assert issues.report(nothing, result) == 1
    assert issues.opened[0][2] == ["security-update", "wp0", "wp1"]
    # The next day, whether the issue is open or was closed.
    assert issues.report(nothing, result) == 0

    # One more advisory: a new issue with all of them.
    url = "https://github.com/element-hq/synapse/security/advisories/GHSA-gww6-985p-v6q7"
    result.advisories.append(upstreams.Finding(url, "GHSA-gww6-985p-v6q7", "严重"))
    assert issues.report(result) == 1
    assert issues.opened[1][1].count("/security/advisories/") == 3
    assert issues.report(result) == 0


def test_one_author_out_of_reach_does_not_keep_the_others_from_being_asked(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    lost = Pin("caddy", "2.11.9", ("server/deploy/compose.yaml",))
    changed = Pin("postgres", "18.7", ("server/deploy/compose.yaml",))
    monkeypatch.setattr(upstreams, "repository_pins", lambda: [lost, changed, SYNAPSE_PIN])

    def get(what: str) -> Any:
        if what.startswith("repos/caddyserver/"):
            raise UpstreamError("gh api: HTTP 503")
        if what == upstreams.POSTGRES_VERSIONS:
            return [{"major": "18", "minor": "7"}]
        return [] if "/issues?" in what else json.loads(json.dumps(SYNAPSE[what]))

    # On a branch: the issue is printed, not opened.
    assert upstreams.main(["check", "--repo", "wmqfl861/usir"], get, get) == 1
    out, err = capsys.readouterr()
    assert "--- would open an issue: 上游的安全更新：Synapse 1.167.1（现在用 1.167.0） (security-update, wp0, wp1)" in out
    assert err.splitlines() == [
        "error: Caddy: UpstreamError: gh api: HTTP 503",
        "error: PostgreSQL: KeyError: 'latestMinor'",
    ]
