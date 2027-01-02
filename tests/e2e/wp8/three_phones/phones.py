# SPDX-License-Identifier: AGPL-3.0-only
"""A phone without pages: app/test/three_phones/phone.dart as a process of its
own, which does what it is told and can be killed at any moment.
"""

# The program and the library that it starts are the ones from this checkout.
# ruff: noqa: S603

from __future__ import annotations

import json
import os
import subprocess
import threading
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any, BinaryIO

from lines import Line

#: How long a phone may take for one thing, in seconds. Most take milliseconds; what goes
#: to a server that cannot be reached gives up after half a minute.
PATIENCE = 60


class CoreError(Exception):
    """The core library refused or failed."""

    def __init__(self, code: str, message: str = "") -> None:
        super().__init__(f"{code} {message}".strip())
        self.code = code


class Killed(Exception):
    """The phone was killed before it answered: the thing may be done or not."""


class Answer:
    """What a phone answers, once it does."""

    def __init__(self, what: str) -> None:
        self.what = what
        self._came = threading.Event()
        self._line: dict[str, Any] | None = None

    def put(self, line: dict[str, Any] | None) -> None:
        if not self._came.is_set():
            self._line = line
            self._came.set()

    def get(self, patience: float = PATIENCE) -> Any:
        if not self._came.wait(patience):
            raise TimeoutError(f"no answer: {self.what}")
        if self._line is None:
            raise Killed(self.what)
        if "error" in self._line:
            raise CoreError(self._line["error"], self._line.get("message", ""))
        return self._line["ok"]


class Phone:
    """One phone, whose account and messages stay in `home` when it is killed."""

    def __init__(
        self,
        program: Path,
        library: Path,
        home: Path,
        name: str,
        server: str,
        line: Line | None = None,
    ) -> None:
        self.name = name
        self.server = server
        #: What it reaches the servers over, if that can be bad.
        self.line = line
        self.home = home / name
        self.home.mkdir(parents=True, exist_ok=True)
        #: Where the app puts the copies of what the user sends.
        self.copies = home / f"{name}-copies"
        self.copies.mkdir(exist_ok=True)
        #: Whether it has a network, and whether the app is on the screen: in the background
        #: nothing comes to its pages.
        self.online = self.front = True
        #: The places whose page is open.
        self.pages: set[str] = set()
        #: How often it was opened or killed.
        self.starts = 0
        self._command = [str(program), str(self.home), str(library)]
        self._stderr = home / f"{name}.err"
        self._stderr.touch()
        self._heard = self._stderr.stat().st_size
        self._process: subprocess.Popen[bytes] | None = None
        self._waiting: dict[int, Answer] = {}
        self._count = 0

    @property
    def runs(self) -> bool:
        return self._process is not None and self._process.poll() is None

    @property
    def is_in_use(self) -> bool:
        """Whether its owner can do something with it that a server has to hear of."""
        return self.runs and self.front and self.online

    @property
    def crashed(self) -> bool:
        """Whether the app has ended without being told or killed."""
        return self._process is not None and self._process.poll() is not None

    def start(self) -> None:
        self.starts += 1
        with self._stderr.open("ab") as stderr:
            self._process = subprocess.Popen(
                self._command,
                env=os.environ | (self.line.environment if self.line else {}),
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=stderr,
            )
        opened = Answer(f"{self.name} opens the app")
        self._waiting = {0: opened}
        self._count = 0
        self.online = self.front = True
        threading.Thread(
            target=self._listen, args=(self._process.stdout, self._waiting), daemon=True
        ).start()
        opened.get()

    @staticmethod
    def _listen(stdout: BinaryIO, waiting: dict[int, Answer]) -> None:
        for line in stdout:
            try:
                answer = json.loads(line)
            except ValueError:
                continue  # A word of flutter_rust_bridge's, or half a line of one that was killed.
            waiting.pop(answer["id"]).put(answer)
        for left in list(waiting.values()):
            left.put(None)

    def begin(self, do: str, **arguments: Any) -> Answer:
        """Has the phone do something; it goes on with other things meanwhile."""
        self._count += 1
        answer = Answer(f"{self.name}: {do} {str(arguments)[:200]}")
        self._waiting[self._count] = answer
        line = json.dumps({"id": self._count, "do": do, **arguments}) + "\n"
        try:
            self._process.stdin.write(line.encode())
            self._process.stdin.flush()
        except OSError:
            answer.put(None)
        if not self.runs:
            # Nobody listens any more.
            answer.put(None)
        return answer

    def call(self, do: str, **arguments: Any) -> Any:
        return self.begin(do, **arguments).get()

    def kill(self) -> None:
        """As a system does with an app that it wants the memory of."""
        self.starts += 1
        self.pages.clear()
        if self.runs:
            self._process.kill()
            self._process.wait()
        self._process = None

    def quit(self) -> None:
        if self.runs:
            self.call("quit")
            self._process.wait(PATIENCE)
        self._process = None

    def complaints(self) -> list[str]:
        """What went wrong inside of the library since the last time."""
        with self._stderr.open("rb") as stderr:
            stderr.seek(self._heard)
            text = stderr.read()
            self._heard = stderr.tell()
        lines = text.decode(errors="replace").splitlines()
        return [line for line in lines if "panicked" in line or "Unhandled exception" in line]


def eventually[T](what: str, so: Callable[[], T], patience: float = PATIENCE) -> T:
    """Waits until `so` gives something that counts as true, and gives that."""
    end = time.monotonic() + patience
    while not (found := so()):
        if time.monotonic() > end:
            raise TimeoutError(what)
        time.sleep(0.2)
    return found
