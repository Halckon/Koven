"""Compare Ledger's pinned lot-matching assertions and additional policy boundaries.

python3 -B ledger_matching.py CANDIDATE UPSTREAM_BIN REPO REPORT.json
"""
from collections import Counter
import json
import os
from pathlib import Path
import shlex
import sys
import tempfile

from ledger_lot_checks import digest, evidence, run


SCRIPT = Path("test/regress/session-option-script-lot-matching.dat")
PYTHON = Path("test/regress/session-option-read-string.py")
IDENTITY = "25a9eb5ead9dc5869e102ad80fbb00a5776377fb1272a87491dc1c4abe8508c4"
DERIVED = "e202ffe92876a7306932dcc9e80c7c0bc0d137f0a51215f5c8d006e38ed6a772"
READER = "6e427fb4e5194a6aa33801568dce2434433fa15a931a8adcd95d2cdc3c1994ec"


def verify(repo, paths, expected):
    inventory = [(path.as_posix(), digest((repo / path).read_bytes())) for path in paths]
    identity = digest(json.dumps(inventory).encode())
    if identity != expected:
        raise ValueError(("changed upstream inventory", len(paths), identity))


def originals(repo, paths, reader):
    for path in paths:
        source = repo / path
        with reader.RegressFile(source) as entry:
            while case := entry.read_test():
                key = f"{path.relative_to('test').as_posix()}#{entry.line_num}"
                args = shlex.split(case.command.replace(str(source), "$FILE"))
                expected = (case.exitcode, "".join(case.output or []).encode(), "".join(case.error or []).encode())
                if args == ["--lot-matching", "fifo", "python", PYTHON.as_posix()]:
                    group = "python"
                elif args == ["--script", SCRIPT.as_posix()]:
                    group = "script"
                elif path.name == "session-option-infile-lot-matching.test":
                    group = "infile"
                elif "--lot-matching" in args:
                    group = "pipe" if "|" in args else "cli"
                elif path.name == "opt-lot-matching.test":
                    group = "control"
                else:
                    raise ValueError(("unclassified command", key, args))
                yield group, key, source, args, expected


# Acquisition date disagrees with both posting order and price. The first
# disposal splits a total cost and the second sees the remaining inventory.
JOURNAL = b"""2024/01/01 Buy
    Assets:Fund    2 XYZ {$4} [2023/09/02]
    Assets:Cash    $-8

2024/01/02 Buy
    Assets:Fund    3 XYZ {$8} [2023/09/01]
    Assets:Cash    $-24

2024/01/03 Buy
    Assets:Fund    1 ABC {$2} [2023/01/01]
    Assets:Cash    $-2

2024/02/01 Sell
    Assets:Fund    -3.5 XYZ @@ $35
    Assets:Cash    $35
    Income:Gain

2024/02/02 Sell again
    Assets:Fund    -1 XYZ @ $9
    Assets:Cash    $9
    Income:Gain
"""


def derived():
    for policy in ("fifo", "lifo"):
        for command in ("bal Assets:Fund --lots", "bal Income", "reg Assets:Fund --lots", "print"):
            yield policy + "-" + command, ["--lot-matching", policy, *command.split()], 0
    for flags in ("--lot-matching=none", "--lot-matching fifo --lot-matching none",
                  "--lot-matching=lifo", "--lot-matching lifo --lot-matching fifo"):
        yield flags, ["bal", "Assets:Fund", "--lots", *flags.split()], 0
    for policy in ("FIFO", "average"):
        yield "invalid-" + policy, ["--lot-matching", policy, "bal"], 1
    yield "missing", ["bal", "--lot-matching"], 1


def invoke(exe, options, env, source, args):
    if "|" in args:
        if args[:10] != ["-f", "$FILE", "--lot-matching", "fifo", "print", "|", "$ledger", "-f", "-", "bal"]:
            raise ValueError(("unexpected pipeline", args))
        first = run(exe, [*options, "-f", source, *args[2:5]], b"", env)
        if first[0] or first[2]:
            return first, first
        return run(exe, [*options, *args[7:]], first[1], env), first
    return run(exe, [*options, "-f", source or "-", *args], b"" if source else JOURNAL, env), None


def check(candidate, upstream, repo, output):
    paths = sorted(p.relative_to(repo) for p in (repo / "test").rglob("*.test")
                   if b"--lot-matching" in p.read_bytes())
    verify(repo, paths + [SCRIPT, PYTHON], IDENTITY)
    verify(repo, [Path("test/RegressTests.py"), Path("test/LedgerHarness.py")], READER)
    sys.path.insert(0, str(repo / "test"))
    import RegressTests
    from LedgerHarness import LedgerHarness, sanitized_env
    RegressTests.harness = LedgerHarness(upstream, repo)
    options = ["--args-only", "--columns=80", "--now=" + RegressTests.NOW]
    env = sanitized_env()
    cases = list(originals(repo, paths, RegressTests))
    groups = Counter(group for group, *_ in cases)
    if groups != dict(cli=47, pipe=2, script=1, infile=1, control=1, python=1):
        raise ValueError(groups)
    # The pinned build excludes the Python bindings. Never execute the .py file.
    version = run(upstream, ["--args-only", "--version"], b"", env)
    if version[0] or b"without Python support" not in version[1]:
        raise ValueError(("unexpected Python support", version))
    extra = list(derived())
    if digest(JOURNAL + json.dumps(extra).encode()) != DERIVED:
        raise ValueError("changed derived inputs")
    cases.extend(("derived", key, None, args, status) for key, args, status in extra)
    rows, skipped = {}, {}
    passed = Counter()
    cwd = Path.cwd()
    with tempfile.TemporaryDirectory(dir=output.parent) as folder:
        fixture = Path(folder) / SCRIPT
        fixture.parent.mkdir(parents=True)
        fixture.write_bytes((repo / SCRIPT).read_bytes())
        os.chdir(folder)
        try:
            for group, key, source, args, expected in cases:
                if key in rows or key in skipped:
                    raise ValueError(("duplicate", key))
                if group == "python":
                    skipped[key] = "upstream built without Python support"
                    continue
                ref, producer = invoke(upstream, options, env, source, args)
                if source:
                    if ref != expected or (producer and (producer[0] or producer[2])):
                        raise ValueError(("invalid reference", key, ref, expected))
                else:
                    valid_streams = (ref[2] and not ref[1]) if expected else (ref[1] and not ref[2])
                    if ref[0] != expected or not valid_streams:
                        raise ValueError(("invalid derived reference", key, ref))
                actual, first = invoke(candidate, options, env, source, args)
                if actual[0] < 0:
                    raise ValueError(("signal", key, actual[0]))
                match = actual == ref and first == producer
                row = rows[key] = dict(group=group, args=args, reference=evidence(ref),
                                       candidate=evidence(actual), match=match)
                if producer:
                    row["stage"] = "print" if first[0] or first[2] else "pipe"
                    row["print"] = dict(reference=evidence(producer), candidate=evidence(first))
                if not match:
                    row["diff"] = [[left.decode(errors="replace"), right.decode(errors="replace")]
                                   for left, right in zip(ref[1:], actual[1:]) if left != right]
                passed[group] += int(match)
        finally:
            os.chdir(cwd)
    summary = {group: [passed[group], total] for group, total in Counter(r["group"] for r in rows.values()).items()}
    print(summary, "skipped", skipped)
    report = dict(identity=IDENTITY, derived_identity=DERIVED, summary=summary, skipped=skipped, cases=rows)
    with output.open("x") as out:
        json.dump(report, out, indent=2, sort_keys=True)
        out.write("\n")
    return int(sum(passed.values()) != len(rows))


if __name__ == "__main__":
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
