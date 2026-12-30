# SPDX-License-Identifier: AGPL-3.0-only
"""Breaks the server's module in one place at a time, and runs the tests that go through it.

    python3 try/mutate.py <package>... [--shard K/N] [--workers 4] [--minutes 330]

What no test notices is printed: file, line, function, and what was changed into what.
"""

import argparse, ast, collections, os, shutil, sqlite3, subprocess, sys, tempfile, threading, time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MODULE = Path("server/synapse-modules")
FLIP = {ast.Lt: "<=", ast.LtE: "<", ast.Gt: ">=", ast.GtE: ">", ast.Eq: "!=", ast.NotEq: "==",
        ast.Is: "is not", ast.IsNot: "is", ast.In: "not in", ast.NotIn: "in"}
SWAP = {ast.Add: "-", ast.Sub: "+", ast.Mult: "/", ast.FloorDiv: "*", ast.Div: "*"}
QUIET = ("logger.", "logging.", "warnings.", "super().__init__")


class Finder(ast.NodeVisitor):
    def __init__(self, text):
        self.text, self.found, self.names = text, [], []
        self.starts = [0]
        for line in text.encode().split(b"\n"):
            self.starts.append(self.starts[-1] + len(line) + 1)
        self.raw = text.encode()

    def at(self, node):
        return (self.starts[node.lineno - 1] + node.col_offset,
                self.starts[node.end_lineno - 1] + node.end_col_offset)

    def source(self, node):
        a, b = self.at(node)
        return self.raw[a:b].decode()

    def change(self, node, new, was=None):
        a, b = self.at(node)
        self.found.append((node.lineno, node.end_lineno, a, b, new, ".".join(self.names), was or self.source(node)))

    def named(self, node):
        self.names.append(node.name)
        for inner in node.body:
            if not (isinstance(inner, ast.Expr) and isinstance(inner.value, ast.Constant)):
                self.visit(inner)
        self.names.pop()

    visit_FunctionDef = visit_AsyncFunctionDef = visit_ClassDef = named

    def visit_AnnAssign(self, node):
        if node.value:
            self.visit(node.value)

    def visit_Assert(self, node):
        pass

    def visit_JoinedStr(self, node):
        pass

    def visit_Compare(self, node):
        if len(node.ops) == 1 and type(node.ops[0]) in FLIP:
            self.change(node, f"({self.source(node.left)} {FLIP[type(node.ops[0])]} {self.source(node.comparators[0])})")
        self.generic_visit(node)

    def visit_BoolOp(self, node):
        word = " and " if isinstance(node.op, ast.And) else " or "
        parts = [f"({self.source(v)})" for v in node.values]
        for i in range(len(parts)):
            self.change(node, "(" + word.join(parts[:i] + parts[i + 1:]) + ")", f"{self.source(node.values[i])} [in {word.strip()}]")
        self.generic_visit(node)

    def visit_UnaryOp(self, node):
        if isinstance(node.op, ast.Not):
            self.change(node, f"({self.source(node.operand)})")
        self.generic_visit(node)

    def visit_If(self, node):
        if "TYPE_CHECKING" in self.source(node.test):
            return
        self.change(node.test, "False")
        self.change(node.test, "True")
        self.generic_visit(node)

    def visit_IfExp(self, node):
        self.change(node.test, "False")
        self.change(node.test, "True")
        self.generic_visit(node)

    def visit_Return(self, node):
        if node.value and not (isinstance(node.value, ast.Constant) and node.value.value is None):
            self.change(node, "return None")
        self.generic_visit(node)

    def visit_Raise(self, node):
        self.change(node, "pass")

    def visit_Expr(self, node):
        call = node.value.value if isinstance(node.value, ast.Await) else node.value
        if isinstance(call, ast.Call):
            if self.source(call).startswith(QUIET) or self.source(call.func).endswith((".inc", ".observe", ".labels")):
                return
            self.change(node, "pass")
        self.generic_visit(node)

    def visit_Constant(self, node):
        if node.value is True or node.value is False:
            self.change(node, str(not node.value))
        elif type(node.value) is int:
            self.change(node, str(node.value + 1))

    def visit_BinOp(self, node):
        if type(node.op) in SWAP and not isinstance(node.left, (ast.Constant, ast.JoinedStr)) or (
            type(node.op) in SWAP and isinstance(node.left, ast.Constant) and type(node.left.value) is int
        ):
            self.change(node, f"({self.source(node.left)} {SWAP[type(node.op)]} {self.source(node.right)})")
        self.generic_visit(node)

    def visit_Continue(self, node):
        self.change(node, "pass")

    def visit_Break(self, node):
        self.change(node, "pass")


def copy_tree(to):
    """The module as files of its own; everything else of the repository as it is."""
    (to / "server").mkdir(parents=True)
    for one in ROOT.iterdir():
        if one.name not in ("server", ".git"):
            (to / one.name).symlink_to(one)
    for one in (ROOT / "server").iterdir():
        if one.name != "synapse-modules":
            (to / "server" / one.name).symlink_to(one)
    shutil.copytree(ROOT / MODULE, to / MODULE, ignore=shutil.ignore_patterns("__pycache__", ".*cache"))
    return to / MODULE


def coverage(where, folders, workers):
    """Which tests go through which line."""
    rc = where / "rc"
    rc.write_text("[run]\ndynamic_context = test_function\nsource = usir_synapse\n")
    waiting, running = sorted(folders, key=lambda f: -sum(p.stat().st_size for p in f.rglob("*.py"))), []
    trees = [copy_tree(where / f"cov{i}") for i in range(workers)]

    def work(i):
        while waiting:
            folder = waiting.pop(0)
            env = os.environ | {"COVERAGE_FILE": str(where / f"data.{folder.name}"), "PYTHONDONTWRITEBYTECODE": "1"}
            done = subprocess.run([sys.executable, "-m", "coverage", "run", f"--rcfile={rc}", "-m", "pytest", "-q",
                                   "-p", "no:cacheprovider", f"tests/{folder.name}"], cwd=trees[i], env=env, capture_output=True, text=True)
            print(f"  {folder.name}: {done.stdout.strip().splitlines()[-1][:150]}", flush=True)

    threads = [threading.Thread(target=work, args=(i,)) for i in range(workers)]
    [t.start() for t in threads]
    [t.join() for t in threads]
    lines = collections.defaultdict(set)
    for data in where.glob("data.*"):
        db = sqlite3.connect(data)
        contexts = dict(db.execute("SELECT id, context FROM context"))
        files = {i: str(p).split("/synapse-modules/")[1] for i, p in db.execute("SELECT id, path FROM file")}
        for file, context, bits in db.execute("SELECT file_id, context_id, numbits FROM line_bits"):
            for byte, value in enumerate(bits):
                for bit in range(8):
                    if value & (1 << bit):
                        lines[files[file], byte * 8 + bit].add(contexts[context])
    return lines


def node_id(tree, context):
    parts = context.split(".")
    for i in range(len(parts), 0, -1):
        file = "/".join(parts[:i]) + ".py"
        if (tree / file).exists():
            return "::".join([file, *(p for p in parts[i:] if p != "<locals>")])
    return None


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("packages", nargs="+")
    parser.add_argument("--shard", default="0/1")
    parser.add_argument("--workers", type=int, default=4)
    parser.add_argument("--minutes", type=float, default=330)
    options = parser.parse_args()
    end = time.monotonic() + 60 * options.minutes
    where = Path(tempfile.mkdtemp(prefix="mutate-"))
    folders = [f for f in (ROOT / MODULE / "tests").iterdir() if f.is_dir() and f.name not in ("integration", "deploy", "__pycache__", "dev")]
    covered = coverage(where, folders, options.workers)
    print(f"{len(covered)} lines covered", flush=True)
    changes = []
    for package in options.packages:
        for file in sorted((ROOT / MODULE / "usir_synapse").glob(package)):
            name = str(file.relative_to(ROOT / MODULE))
            finder = Finder(file.read_text())
            finder.visit(ast.parse(finder.text))
            changes += [(name, *it) for it in finder.found]
    shard, of = map(int, options.shard.split("/"))
    changes = changes[shard::of]
    print(f"{len(changes)} changes", flush=True)
    counts, lock, waiting = collections.Counter(), threading.Lock(), list(changes)

    def work(number):
        tree = copy_tree(where / f"tree{number}")
        env = os.environ | {"PYTHONDONTWRITEBYTECODE": "1"}
        while time.monotonic() < end:
            with lock:
                if not waiting:
                    return
                name, first, last, a, b, new, inside, was = waiting.pop(0)
            contexts = set().union(*(covered.get((name, line), set()) for line in range(first, last + 1)))
            folder = name.split("/")[1]
            ids = sorted({node_id(tree, c) for c in contexts if c} - {None}, key=lambda i: (f"tests/{folder}/" not in i, i))
            if not ids and "" in contexts and (tree / "tests" / folder).is_dir():
                ids = [f"tests/{folder}"]  # Only while something is set up, or as it is imported.
            what = f"{name}:{first} [{inside}] {' '.join(was.split())[:110]}  →  {' '.join(new.split())[:110]}"
            if not ids:
                with lock:
                    counts["no test"] += 1
                    print(f"NOTEST {what}", flush=True)
                continue
            file = tree / name
            raw = file.read_bytes()
            file.write_bytes(raw[:a] + new.encode() + raw[b:])
            try:
                done = subprocess.run([sys.executable, "-m", "pytest", "-x", "-q", "--no-header", "-p", "no:cacheprovider", *ids[:400]],
                                      cwd=tree, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=240)
                found = done.returncode != 0
                if done.returncode not in (0, 1, 2):
                    with lock:
                        counts[f"exit {done.returncode}"] += 1
                        if counts[f"exit {done.returncode}"] < 4:
                            print(f"EXIT {done.returncode} {what}\n{done.stdout.decode()[-400:]}", flush=True)
            except subprocess.TimeoutExpired:
                found = True
            file.write_bytes(raw)
            with lock:
                counts["found" if found else "missed"] += 1
                if not found:
                    print(f"MISSED {what}  ({len(ids)} tests)", flush=True)

    threads = [threading.Thread(target=work, args=(n,)) for n in range(options.workers)]
    [t.start() for t in threads]
    [t.join() for t in threads]
    print(f"== {options.packages} {options.shard}: {dict(counts)}, {len(waiting)} not tried", flush=True)
    shutil.rmtree(where)


if __name__ == "__main__":
    main()
