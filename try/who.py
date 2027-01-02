# SPDX-License-Identifier: AGPL-3.0-only
"""An experiment, not to be merged: whose memory it is, out of the heap profiles that
jemalloc writes. Each stack counts for the three innermost functions of ours or of the
Matrix SDK's in it.

    who.py <program> <profile> [<earlier profile>] [<lines>]
"""

import collections
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

OURS = re.compile(r"(usir_|matrix_sdk)")
KNOWN = re.compile(
    r"(rtc|webrtc|hyper|reqwest|rustls|sqlite3|Dart|tokio|h2|eyeball|imbl|moka|aws_lc|OPENSSL)"
)


def jeprof():
    """jeprof leaves out everything in angle brackets, which for Rust is nearly all."""
    text = Path(shutil.which("jeprof")).read_text()
    begins = text.index("sub ShortFunctionName")
    ends = text.index("return $function;", begins)
    plain = "sub ShortFunctionName {\n  my $function = shift;\n  $function =~ s/<[0-9a-f]{16}>$//;\n  "
    script = Path(tempfile.gettempdir()) / "jeprof-whole-names"
    script.write_text(text[:begins] + plain + text[ends:])
    return script


def stacks(program, heap):
    command = ["perl", str(jeprof()), "--collapsed", "--show_bytes", str(program), str(heap)]
    told = subprocess.run(command, capture_output=True, text=True, check=False).stdout
    for line in told.splitlines():
        stack, _, size = line.rpartition(" ")
        if stack and size.isdigit():
            yield stack.split(";"), int(size)


def plain(name):
    """Without the types in angle brackets, but for that of a method."""

    def method(match):
        return re.sub(r"^&?(?:mut )?", "", match[1]) + "::"

    name = re.sub(r"^<(.*?)(?: as [^<>]*(?:<.*>)?)?>::", method, name)
    out, depth = [], 0
    for letter in name:
        depth += letter == "<"
        if not depth:
            out.append(letter)
        depth -= letter == ">" and depth > 0
    return "".join(out).replace("::::", "::")


def sums(program, heap):
    by = collections.Counter()
    for stack, size in stacks(program, heap):
        names = [plain(name) for name in stack]
        ours = [name for name in names if OURS.match(name) and "::worker::" not in name]
        if ours:
            who = " < ".join(reversed(ours[-3:]))
        else:
            known = (name for name in reversed(names) if KNOWN.match(name))
            who = f"({next(known, names[-1])})"
        sqlite = "sqlite " if any("sqlite3" in name for name in names) else ""
        by[sqlite + who] += size
    return by


def told(by, lines):
    first = sorted(by.items(), key=lambda it: -abs(it[1]))[:lines]
    return "\n".join(f"{size:>12} {who[:330]}" for who, size in first)


def holds(now, lines=25):
    return f"{sum(now.values())} bytes\n{told(now, lines)}"


def grew(before, now, lines=40):
    by = {who: now[who] - before[who] for who in now | before}
    return f"from {sum(before.values())} to {sum(now.values())} bytes\n{told(by, lines)}"


if __name__ == "__main__":
    program, *heaps = sys.argv[1:]
    found = [sums(program, heap) for heap in heaps]
    print(holds(found[0]) if len(found) == 1 else grew(found[1], found[0]))
