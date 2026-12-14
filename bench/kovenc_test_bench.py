#!/usr/bin/env python3
"""Measure verified end-to-end kovenc test invocations on generated projects."""

import argparse
from hashlib import sha256
import json
from pathlib import Path
import platform
import subprocess
import tempfile
from time import perf_counter_ns

SIZES = (1, 10, 50, 100)
MODES = {"list": ["--list"], "filter": ["--filter", "sample.testCase001"], "full": []}
CASES = "tests/sample/cases.ko"
MANIFEST = """schema = "koven.project"
version = 1
[project]
name = "sample"
language-version = "1"
source-roots = ["src"]
test-roots = ["tests"]
"""


def project(root, size):
    cases = "package sample\nimport koven.test.assertEquals\n" + "".join(
        f"fun testCase{i:03}(): Unit {{ assertEquals(7, count()) }}\n"
        for i in range(1, size + 1)
    )
    files = {
        "project.toml": MANIFEST,
        "src/sample/model.ko": "package sample\ninternal fun count(): Int = 7\n",
        CASES: cases,
    }
    hashes = {}
    for name, source in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        data = source.encode()
        path.write_bytes(data)
        hashes[name] = sha256(data).hexdigest()
    return hashes


def validate(stdout, size, mode):
    rows = [json.loads(line) for line in stdout.decode().splitlines()]
    listing = mode == "list"
    selected = 1 if mode == "filter" else size
    if len(rows) != selected + 1:
        raise ValueError(f"expected {selected} cases and a summary, got {len(rows)} rows")
    common = {"schema": "koven.test-event", "version": 1}
    expected = []
    for i, row in enumerate(rows[:-1], 1):
        case = dict(common, event="listed" if listing else "test",
                    name=f"sample.testCase{i:03}",
                    location={"path": CASES, "line": i + 2, "column": 5})
        if not listing:
            duration = row.get("duration_ms") if isinstance(row, dict) else None
            if type(duration) is not int or duration < 0:
                raise ValueError(f"invalid duration at event {i}")
            case.update(outcome="passed", duration_ms=duration, exit_code=0,
                        signal=None, timeout_seconds=None, stdout="", stderr="",
                        stdout_truncated=False, stderr_truncated=False)
        expected.append(case)
    expected.append(dict(common, event="summary", mode="list" if listing else "run",
                         status="listed" if listing else "passed", selected=selected,
                         filtered_out=size - selected, passed=0 if listing else selected,
                         failed=0, not_run=selected if listing else 0))
    # Compare JSON types strictly. Python dictionary equality accepts False as 0.
    for i, (actual, wanted) in enumerate(zip(rows, expected), 1):
        if json.dumps(actual, sort_keys=True) != json.dumps(wanted, sort_keys=True):
            raise ValueError(f"unexpected event {i}: {actual!r}")


def measure(compiler, manifest, size, mode):
    command = [compiler, "--message-format=json", "test", "--project", manifest, *MODES[mode]]
    start = perf_counter_ns()
    result = subprocess.run(command, capture_output=True)
    elapsed = perf_counter_ns() - start
    if result.returncode or result.stderr:
        raise ValueError(f"exit {result.returncode}: {result.stderr!r} {result.stdout[-500:]!r}")
    validate(result.stdout, size, mode)
    return elapsed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--size", type=int, choices=SIZES, action="append")
    parser.add_argument("--rounds", type=int, default=1)
    args = parser.parse_args()
    sizes = args.size or SIZES
    if args.rounds < 1 or len(set(sizes)) != len(sizes):
        parser.error("use positive --rounds and distinct sizes")
    compiler = args.compiler.resolve()
    report = {
        "schema": "koven-test-bench/1",
        "host": {"system": platform.system(), "release": platform.release(),
                 "machine": platform.machine()},
        "compiler_sha256": sha256(compiler.read_bytes()).hexdigest(),
        "rounds": args.rounds,
        "arguments": MODES,
        "projects": [],
    }
    for size in sizes:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            samples = []
            report["projects"].append({"size": size, "input_sha256": project(root, size),
                                       "wall_ns": samples})
            for number in range(1, args.rounds + 1):
                times = {}
                for mode in MODES:
                    try:
                        times[mode] = measure(compiler, root / "project.toml", size, mode)
                    except (OSError, ValueError) as error:
                        parser.error(f"size={size} round={number} mode={mode}: {error}")
                samples.append(times)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
