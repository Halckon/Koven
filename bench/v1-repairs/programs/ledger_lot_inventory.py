"""Replay the pinned lot display switches, including the two print pipelines."""
from collections import Counter
import json
import os
from pathlib import Path
import re
import shlex
import sys
import tempfile

from ledger_lot_checks import digest, evidence, run

SELECTION = re.compile(r"--(?:lots(?:-(?:actual|fifo|lifo))?|lot-(?:prices|dates|tags|notes))(?=\s|$)")
FIXTURE = Path("test/regress/balance-assignment-lot-amount.dat")


def inventory(repo, reader):
    for section in ("baseline", "regress", "manual"):
        for path in sorted((repo / "test" / section).glob("*.test")):
            if b"--lot" not in path.read_bytes():
                continue
            with reader.RegressFile(path) as entry:
                while case := entry.read_test():
                    if not SELECTION.search(case.command.strip()):
                        continue
                    name = f"{path.relative_to(repo/'test').as_posix()}#{entry.line_num}"
                    args = shlex.split(case.command)
                    if "|" in args:
                        if args[:6] != ["-f", str(path), "--lot-matching", "fifo", "print", "|"]:
                            raise ValueError(("unexpected producer", name))
                        args[1] = "$FILE"
                    expected = case.exitcode, "".join(case.output).encode(), "".join(case.error or []).encode()
                    yield name, path, args, expected


def invoke(binary, args, path, env, now):
    options = ["--args-only", "--now="+now]
    if not any(arg.startswith("--columns") for arg in args):
        options.append("--columns=80")
    if "|" in args:
        if args[6:10] != ["$ledger", "-f", "-", "bal"]:
            raise ValueError(("unexpected consumer", args))
        first = run(binary, [*options, "-f", path, *args[2:5]], b"", env)
        if first[0] or first[2]:
            return first, "print"
        return run(binary, [*options, *args[7:]], first[1], env), "pipe"
    operands = [] if "-f" in args else ["-f", path]
    return run(binary, [*options, *operands, *args], b"", env), "direct"


def check(candidate, reference, repo, output):
    sys.path.insert(0, str(repo / "test"))
    import RegressTests
    from LedgerHarness import LedgerHarness, sanitized_env
    RegressTests.harness = LedgerHarness(reference, repo)
    env = sanitized_env()
    cases = list(inventory(repo, RegressTests))
    source = [(key, digest(path.read_bytes()), args) for key, path, args, _ in cases]
    identity = digest(json.dumps([digest((repo/FIXTURE).read_bytes()), source], separators=(",", ":")).encode())
    if len(cases) != 248 or identity != "12e51162e78a2a9cac353c562ae501a3ed98d8bc1b32be48133ec82a7c490d4a":
        raise ValueError((len(cases), identity))
    rows = {}
    cwd = Path.cwd()
    with tempfile.TemporaryDirectory() as folder:
        fixture = Path(folder)/FIXTURE
        fixture.parent.mkdir(parents=True)
        fixture.write_bytes((repo/FIXTURE).read_bytes())
        os.chdir(folder)
        try:
            for key, path, args, expected in cases:
                ref, stage = invoke(reference, args, path, env, RegressTests.NOW)
                if ref != expected or stage == "print" or key in rows:
                    raise ValueError(("invalid upstream result", key, stage, ref, expected))
                actual, step = invoke(candidate, args, path, env, RegressTests.NOW)
                result = "matched" if ref == actual and step == stage else "different"
                if actual[0] == 64:
                    result = "unsupported"
                if actual[0] < 0:
                    raise ValueError((key, "signal", actual[0]))
                rows[key] = dict(reference=evidence(ref), candidate=evidence(actual), stage=step, result=result)
        finally:
            os.chdir(cwd)
    # Pin each previously matching ID and its streams. Equal counts can hide regressions.
    matched = [(k, r["reference"]) for k, r in sorted(rows.items()) if r["result"] == "matched"]
    signature = digest(json.dumps(matched, separators=(",", ":"), sort_keys=True).encode())
    if signature != "a96e54dc1a05ae41f29dbb78cee00a7d8e2b0a97231225a4c370e795fa51824d":
        raise ValueError(("lot matches changed", len(matched), signature))
    states = sorted((key, row["result"], row["stage"]) for key, row in rows.items())
    if digest(json.dumps(states, separators=(",", ":")).encode()) != "ae6cc60e1e7d4c724b298de4cbc56f098819c77dfe1aa71c400b483961b495a7":
        raise ValueError("lot failure categories changed")
    counts = Counter(row["result"] for row in rows.values())
    print(identity, counts)
    report = dict(identity=identity, summary=counts, cases=rows)
    with output.open("x") as out:
        json.dump(report, out, indent=2, sort_keys=True)
        out.write("\n")


if __name__ == "__main__":
    check(*(Path(arg).resolve() for arg in sys.argv[1:]))
