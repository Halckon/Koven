#!/usr/bin/env python3
"""Measure verified end-to-end kovenc test invocations on generated projects."""

import argparse
from hashlib import sha256
import json
import os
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
name = "{name}"
language-version = "1"
source-roots = ["src"]
"""
TEST_ROOTS = 'test-roots = ["tests"]\n'
WORKSPACE = """schema = "koven.project"
version = 1
[workspace]
members = ["app", "lib"]
"""
DEPENDENCIES = """[dependencies]
lib = { path = "../lib" }
"""


def project(root, size, workspace_member=False):
    imports = "package sample\nimport koven.test.assertEquals\n"
    if workspace_member:
        imports += "import lib.expected\n"
    expected = "expected()" if workspace_member else "7"
    cases = imports + "".join(
        f"fun testCase{i:03}(): Unit {{ assertEquals({expected}, count()) }}\n"
        for i in range(1, size + 1)
    )
    prefix = "app/" if workspace_member else ""
    files = {
        prefix + "src/sample/model.ko": "package sample\ninternal fun count(): Int = 7\n",
        prefix + CASES: cases,
    }
    if workspace_member:
        files["project.toml"] = WORKSPACE
        files["app/project.toml"] = MANIFEST.format(name="app") + TEST_ROOTS + DEPENDENCIES
        files["lib/project.toml"] = MANIFEST.format(name="lib")
        files["lib/src/lib/model.ko"] = "package lib\npublic fun expected(): Int = 7\n"
    else:
        files["project.toml"] = MANIFEST.format(name="sample") + TEST_ROOTS
    hashes = {}
    for name, source in files.items():
        path = root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        data = source.encode()
        path.write_bytes(data)
        hashes[name] = sha256(data).hexdigest()
    return hashes


def validate(stdout, size, mode, workspace_member=False):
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
                    location={"path": CASES, "line": i + (3 if workspace_member else 2),
                              "column": 5})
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


def validate_timings(stderr, size, mode, elapsed):
    def unique_fields(pairs):
        fields = dict(pairs)
        if len(fields) != len(pairs):
            raise ValueError("duplicate timing field")
        return fields

    lines = stderr.decode().splitlines()
    if len(lines) != 1:
        raise ValueError("expected one timing line on stderr")
    row = json.loads(lines[0], object_pairs_hook=unique_fields)
    if (not isinstance(row, dict) or set(row) != {"schema", "stages"}
            or row["schema"] != "koven.test-timings/1"):
        raise ValueError("unexpected timing schema")
    stages = row["stages"]
    executed = {"list": 0, "filter": 1, "full": size}[mode]
    counts = dict(prepare=1, discover=1, recheck=executed, entry=executed,
                  emit=executed, link=executed, run=executed)
    if not isinstance(stages, dict) or stages.keys() != counts.keys():
        raise ValueError("unexpected timing stages")
    total = 0
    for name, expected in counts.items():
        stage = stages[name]
        if not isinstance(stage, dict) or set(stage) != {"count", "ns"}:
            raise ValueError(f"unexpected fields for {name}")
        count, ns = stage["count"], stage["ns"]
        allowed = (0, expected) if name == "recheck" else (expected,)
        if type(count) is not int or count not in allowed:
            raise ValueError(f"unexpected {name} count: {count!r}")
        if type(ns) is not int or ns < 0 or (count == 0 and ns != 0):
            raise ValueError(f"invalid {name} time: {ns!r}")
        total += ns
    if total > elapsed:
        raise ValueError(f"stages took {total} ns, exceeding wall time {elapsed} ns")
    return stages


def measure(compiler, manifest, size, mode, timings=False, workspace_member=False):
    target = (["--workspace", manifest, "--member", "app"] if workspace_member
              else ["--project", manifest])
    command = [compiler, "--message-format=json", "test", *target, *MODES[mode]]
    options = {"env": dict(os.environ, KOVENC_TEST_TIMINGS="1")} if timings else {}
    start = perf_counter_ns()
    result = subprocess.run(command, capture_output=True, **options)
    elapsed = perf_counter_ns() - start
    if result.returncode or (result.stderr and not timings):
        raise ValueError(f"exit {result.returncode}: {result.stderr!r} {result.stdout[-500:]!r}")
    validate(result.stdout, size, mode, workspace_member)
    stages = validate_timings(result.stderr, size, mode, elapsed) if timings else None
    return elapsed, stages


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--size", type=int, choices=SIZES, action="append")
    parser.add_argument("--rounds", type=int, default=1)
    parser.add_argument("--workspace-member", action="store_true",
                        help="test app in a workspace with a direct dependency on lib")
    parser.add_argument("--timings", action="store_true",
                        help="collect stage timings from a test-timings build")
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
    if args.workspace_member:
        report["workspace_member"] = "app"
    for size in sizes:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            inputs = project(root, size, args.workspace_member)
            sample = {"size": size, "input_sha256": inputs, "wall_ns": []}
            if args.timings:
                sample["stages"] = []
            report["projects"].append(sample)
            for number in range(1, args.rounds + 1):
                times = {}
                stages = {}
                for mode in MODES:
                    try:
                        times[mode], stages[mode] = measure(
                            compiler, root / "project.toml", size, mode, args.timings,
                            args.workspace_member)
                    except (OSError, ValueError) as error:
                        parser.error(f"size={size} round={number} mode={mode}: {error}")
                sample["wall_ns"].append(times)
                if args.timings:
                    sample["stages"].append(stages)
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
