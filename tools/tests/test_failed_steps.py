# SPDX-License-Identifier: AGPL-3.0-only
"""failed_steps.py: which steps of a run failed, and what they printed."""

import json

import pytest

import failed_steps

RUN = "https://github.com/o/r/actions/runs/7"


def step(name: str, conclusion: str | None, began: str = "", over: str = "") -> dict:
    """Times are of the 27th from 12:00 on, and of the 28th before."""

    def full(time: str) -> str:
        return f"2026-12-{27 if time >= '12' else 28}T{time}Z"

    return {
        "name": name,
        "conclusion": conclusion,
        "started_at": full(began) if began else None,
        "completed_at": full(over) if over else None,
    }


def job(number: int, name: str, conclusion: str | None, *steps: dict, runner: int = 5) -> dict:
    address = f"{RUN}/job/{number}"
    return {
        "id": number,
        "name": name,
        "conclusion": conclusion,
        "steps": list(steps),
        "runner_id": runner,
        "html_url": address,
    }


@pytest.fixture
def github(monkeypatch):
    """What GitHub answers: the jobs of run 7, and the logs by the job's number."""
    answers: dict = {"jobs": [], "logs": {}}

    def ask(what: str) -> str:
        path = what.removeprefix("repos/o/r/actions/")
        if path.startswith("runs/7/jobs"):
            return json.dumps({"jobs": answers["jobs"]})
        return answers["logs"][int(path.split("/")[1])]

    monkeypatch.setattr(failed_steps, "ask", ask)
    monkeypatch.setattr(failed_steps, "REPOSITORY", "o/r")
    return answers


def said(capsys, *arguments: str) -> str:
    assert failed_steps.main(list(arguments)) == 0
    return capsys.readouterr().out


def test_a_line_for_each_job_that_did_not_pass(github, capsys) -> None:
    github["jobs"] = [
        job(1, "app", "success", step("build", "success", "22:01:00", "22:05:00")),
        job(
            2,
            "devserver",
            "failure",
            step("sign-in (WP1)", "failure", "22:10:07", "22:11:10"),
            step("blocking (WP10)", "skipped"),
            step("reports (WP10)", "failure", "23:59:58", "00:00:41"),
        ),
        job(3, "android", "cancelled", step("build", "cancelled", "22:00:00", "23:00:00")),
        job(4, "ios", "cancelled", runner=0),
        # The other steps of a job may go on after one has failed.
        job(5, "resources", None, step("many", "failure", "22:20:00", "22:30:00"), step("logs", None, "22:30:00")),
        job(6, "report", None, step("tell", None, "00:01:00")),
        job(9, "summary", "failure", step("verdict", "failure", "00:02:00", "00:02:00")),
    ]
    lines = [
        f"- [devserver]({RUN}/job/2)：sign-in (WP1)（22:10–22:11 UTC），reports (WP10)（23:59–00:00 UTC）",
        f"- [android]({RUN}/job/3)：build（22:00–23:00 UTC，到了时限或者被取消）",
        f"- [ios]({RUN}/job/4)：没有等到机器",
        f"- [resources]({RUN}/job/5)：many（22:20–22:30 UTC）",
    ]
    assert said(capsys, "7").splitlines() == lines
    assert said(capsys, f"{RUN}/job/2?pr=8").splitlines() == lines

    github["jobs"] = github["jobs"][:1]
    assert said(capsys, "7") == "没有失败的步骤\n"
    with pytest.raises(SystemExit):
        failed_steps.main(["https://example.org/7"])


def test_a_job_without_a_machine_is_left_out_once_its_second_try_has_one(github, capsys) -> None:
    android = job(1, "android", "failure", step("pages", "failure", "22:10:07", "22:11:10"))
    first = job(2, "ios", "cancelled", runner=0)
    build = step("build", "failure", "22:20:00", "22:30:00")

    def lines(second: dict, first: dict = first) -> list[str]:
        github["jobs"] = [android, first, second]
        said_of_android, *others = said(capsys, "7").splitlines()
        assert said_of_android == f"- [android]({RUN}/job/1)：pages（22:10–22:11 UTC）"
        return others

    again = "ios (second try)"
    assert lines(job(3, again, "success", step("build", "success"))) == []
    assert lines(job(3, again, "failure", build)) == [f"- [{again}]({RUN}/job/3)：build（22:20–22:30 UTC）"]
    assert lines(job(3, again, "cancelled", runner=0)) == [
        f"- [ios]({RUN}/job/2)：没有等到机器",
        f"- [{again}]({RUN}/job/3)：没有等到机器",
    ]
    # It is not needed when the first one got a machine.
    failed = job(2, "ios", "failure", build)
    assert lines(job(3, again, "skipped", runner=0), failed) == [f"- [ios]({RUN}/job/2)：build（22:20–22:30 UTC）"]


def test_what_the_steps_printed_last(github, capsys) -> None:
    github["jobs"] = [
        job(
            2,
            "devserver",
            "failure",
            step("one", "failure", "23:59:07", "23:59:58"),
            step("two", "failure", "23:59:58", "00:00:03"),
            step("servers' logs", "success", "00:00:03", "00:00:09"),
        ),
        job(5, "resources", None, step("many", "failure", "22:20:00", "22:30:00")),
    ]
    github["logs"][2] = "\ufeff" + "\n".join(
        [
            "2026-12-27T23:59:06.0000000Z before",
            "2026-12-27T23:59:07.0000000Z ##[group]Run one",
            "2026-12-27T23:59:08.1000000Z PASS it opens",
            "2026-12-27T23:59:08.2000000Z \x1b[31mFAIL it shuts\x1b[0m",
            # Some programs print several lines at once.
            "Zeroes are left",
            "2026-12-27T23:59:58.1000000Z PASS it opens again",
            "2026-12-27T23:59:58.2000000Z SOME FAILED",
            "2026-12-27T23:59:58.3000000Z ##[error]Process completed with exit code 1.",
            # In the same second, and the end of it on the next day.
            "2026-12-27T23:59:58.4000000Z ##[group]Run two",
            "2026-12-28T00:00:03.1000000Z ##[error]The operation was canceled.",
            "2026-12-28T00:00:03.2000000Z hs1: error: no",
            "",
        ]
    )
    assert said(capsys, "7", "--log").split("\n\n")[1:] == [
        "=== devserver: one, the end\n"
        "23:59:07 ##[group]Run one\n"
        "23:59:08 FAIL it shuts\n"
        "23:59:08 Zeroes are left\n"
        "23:59:58 SOME FAILED\n"
        "23:59:58 ##[error]Process completed with exit code 1.",
        "=== devserver: two, the end\n"
        "23:59:58 ##[group]Run two\n"
        "00:00:03 ##[error]The operation was canceled.",
        "=== resources: 还没有结束，GitHub 要等它结束才给日志\n",
    ]
    assert said(capsys, "7", "--log", "2").split("\n\n")[1:3] == [
        "=== devserver: one, 1 lines that look wrong\n23:59:08 FAIL it shuts",
        "=== devserver: one, the end\n"
        "23:59:58 SOME FAILED\n"
        "23:59:58 ##[error]Process completed with exit code 1.",
    ]


def test_what_looks_wrong() -> None:
    lines = [
        ("", text)
        for text in """\
test engine::sends ... ok
test engine::rests ... FAILED
thread 'engine::rests' (9353) panicked at usir-dm/src/engine.rs:97:17:
assertion `left == right` failed
  left: 1
 right: 2
stack backtrace:
thread 'engine::rests' (9353) panicked at usir-dm/src/engine.rs:97:17:
assertion `left == right` failed
error: could not compile `usir-dm`
error[E0277]: the trait bound is not satisfied
an error: said by nobody
FAILED tests/test_doors.py::test_shut - assert 500 == 200
FAILURES are rare
ERROR tests/test_doors.py
2026-12-27 22:50:25,606 - ERROR of the server
 FAIL  test/content.test.ts > the guide
##[group]❌ test/door_test.dart: shuts (failed)
##[group]✅ test/door_test.dart: opens
Error: The Dart compiler exited unexpectedly.
usir-dm: cc 6aba46293af7996d3f5bd3780594a0dc7a02e459262223b0a937a3ef6f97e315""".splitlines()
    ]
    wanted = [1, 2, 3, 4, 5, 9, 10, 12, 14, 16, 17, 19, 20]
    assert failed_steps.wrong(lines) == [lines[at] for at in wanted]
    passed = [text for _, text in lines if failed_steps.RIGHT_RE.match(text)]
    assert passed == [lines[0][1], lines[18][1]]


def test_what_flutter_says_of_a_test_on_a_phone(github, capsys) -> None:
    """It is in the file that a later step prints."""
    github["jobs"] = [
        job(
            3,
            "app",
            "failure",
            step("two people", "failure", "22:47:16", "22:51:35"),
            step("test logs", "success", "22:51:35", "22:51:36"),
        ),
    ]
    block = [
        "══╡ EXCEPTION CAUGHT BY FLUTTER TEST FRAMEWORK ╞════════",
        "The following TestFailure was thrown running a test:",
        "nothing found",
        "",
        "#0      fail (package:matcher/src/expect/expect.dart:187:31)",
        "#4      main.<anonymous closure> (file:///w/app/integration_test/two_people_test.dart:151:5)",
        "<asynchronous suspension>",
        "════════════════════════════════════════════════════════",
    ]
    github["logs"][3] = "\n".join(
        [
            "2026-12-27T22:40:00.0Z ══╡ EXCEPTION CAUGHT BY FLUTTER TEST FRAMEWORK ╞═══ of a step that passed",
            "2026-12-27T22:51:35.3Z ##[error]Process completed with exit code 1.",
            *(f"2026-12-27T22:51:35.4Z {line}" for line in block),
            "2026-12-27T22:51:35.4Z 03:44 +0 -1: Some tests failed.",
        ]
    )
    shown = said(capsys, "7", "--log")
    assert shown.split("=== app: Flutter, 1 of 1\n")[1].splitlines() == [
        f"22:51:35 {line}" for line in (*block[:4], block[5], block[7])
    ]


def test_what_the_phone_logged_before_a_test_failed(github, capsys) -> None:
    github["jobs"] = [
        job(
            3,
            "android",
            "failure",
            step("notices", "failure", "23:57:00", "23:58:10"),
            step("the phone", "failure", "23:58:10", "00:02:00"),
            step("emulator log", "success", "00:02:00", "00:02:05"),
        ),
        job(4, "server", "failure", step("tests", "failure", "23:00:00", "23:01:00")),
        job(5, "ios", "failure", step("the phone", "failure", "23:00:00", "23:01:00")),
    ]

    def phone(when: str, text: str) -> str:
        return f"{when}.123  7663  9312 I usir-camera: {text}"

    lines = [
        phone("12-27 23:57:20", "of the notices, 50 seconds before"),
        phone("12-27 23:58:11", "too long before the camera"),
        phone("12-27 23:59:30", "opened"),
        phone("12-28 00:00:31", "closed"),
        phone("12-28 00:00:59", "after the test"),
    ]
    github["logs"][3] = "\n".join(
        [
            "2026-12-27T23:58:10.0Z ##[error]Process completed with exit code 1.",
            "2026-12-27T23:59:28.0Z step 1: allow-camera",
            "2026-12-28T00:00:32.0Z 04:51 +11 -1: a code in front of the camera [E]",
            "2026-12-28T00:02:00.0Z ##[error]Process completed with exit code 1.",
            *(f"2026-12-28T00:02:01.0Z {line}" for line in lines),
        ]
    )
    failed = "2026-12-27T23:01:00.0Z ##[error]Process completed with exit code 1."
    github["logs"][4] = failed
    iphone = [
        "2026-12-27 23:00:58.203 Df Runner[67087:2bb11] (Flutter) flutter: 04:12 +3: files",
        '2026-12-27 23:00:59.715 E  Runner[67087:3818d] [com.apple.UIKit:BackgroundTask] Background Task 3 ("rest")',
    ]
    # The step prints the lines of Flutter twice.
    github["logs"][5] = "\n".join([failed, *(f"2026-12-27T23:01:02.0Z {line}" for line in (iphone[0], *iphone))])
    shown = said(capsys, "7", "--phone").split("\n=== ")
    assert shown[1:] == [
        f"android: the phone before notices, 1 lines\n{lines[0]}\n",
        "android: the phone before 04:51 +11 -1: a code in front of the camera [E], 2 lines\n"
        f"{lines[2]}\n{lines[3]}\n",
        "server: 没有手机的日志\n",
        f"ios: the phone before the phone, 2 lines\n{iphone[0]}\n{iphone[1]}\n",
    ]
    assert "too long before" in said(capsys, "7", "--phone", "150")
