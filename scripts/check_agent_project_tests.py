#!/usr/bin/env python3
"""Replay project test decisions on a temporary copy of the log audit fixture."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from check_agent_pilot import COMMAND_TIMEOUT, ROOT, invoke


FIXTURE = ROOT / "crates/lang-cli/tests/fixtures/kovenc-test"
EXPECTED = ("audit.testEmptyLog", "audit.testLogFile")


def decision(raw, code, names, status, failures=()):
    accepted = status == "passed"
    command = [sys.executable, ROOT / "scripts/agent_test.py", "--exit-code", str(code), *names]
    result = subprocess.run(command, input=raw, capture_output=True, timeout=COMMAND_TIMEOUT)
    if result.returncode != (0 if accepted else 1) or (
            not accepted and not result.stderr.startswith(b"test pass unconfirmed:")):
        raise ValueError(f"unexpected decision for {names}: {result!r}")
    result = subprocess.run([*command, "--json"], input=raw, capture_output=True, timeout=COMMAND_TIMEOUT)
    report = json.loads(result.stdout)
    if result.returncode != int(not accepted) or report.get("status") != status:
        raise ValueError(f"unexpected structured decision for {names}: {result!r}")
    if status == "failed" and [(f["name"], f["outcome"]) for f in report["failures"]] != failures:
        raise ValueError(f"unexpected failures: {report!r}")
    if status == "selection-mismatch" and report["missing"] != [EXPECTED[0]]:
        raise ValueError(f"missing filtered case: {report!r}")


def calibrate(cli, root):
    project = shutil.copytree(FIXTURE, root / "audit")
    command = [cli, "--message-format=json", "test", "--project", project / "project.toml"]

    def replay(status, code, cases, *options):
        raw, errors = invoke([*command, *options], root, code)
        events = [json.loads(line) for line in raw.splitlines()]
        listed = status == "listed"
        failures = [(name, outcome) for name, outcome in cases if outcome not in (None, "passed")]
        summary = dict(event="summary", mode="list" if listed else "run", status=status,
                       selected=len(cases), filtered_out=len(EXPECTED) - len(cases),
                       passed=sum(outcome == "passed" for _, outcome in cases),
                       failed=len(failures), not_run=len(cases) if listed else 0)
        if errors or len(events) != len(cases) + 1 or any(
                row.get("schema") != "koven.test-event" or type(row.get("version")) is not int
                or row["version"] != 1 for row in events):
            raise ValueError(f"expected {status}, got {raw!r}, {errors!r}")
        if any(type(events[-1].get(k)) is not type(v) or events[-1][k] != v
               for k, v in summary.items()):
            raise ValueError(f"expected {summary!r}, got {events[-1]!r}")
        for row, (name, outcome) in zip(events[:-1], cases):
            if (row.get("event"), row.get("name"), row.get("outcome")) != (
                    "listed" if listed else "test", name, outcome):
                raise ValueError(f"unexpected case for {status}: {row!r}")
            if outcome == "exited" and row.get("exit_code") != EXPECTED.index(name):
                raise ValueError(f"unexpected explicit exit: {row!r}")
            if outcome == "aborted" and "assertion failed:" not in row.get("stderr", ""):
                raise ValueError("expected the deliberately failed assertion")
        decision(raw, code, EXPECTED, "selection-mismatch" if status == "passed" and options else status,
                 failures)
        return raw

    empty, log = EXPECTED
    replay("listed", 0, [(empty, None), (log, None)], "--list")
    replay("no-tests", 1, [], "--filter", "NoSuchTest")
    filtered = replay("passed", 0, [(log, "passed")], "--filter", "LogFile")
    decision(filtered, 0, EXPECTED[1:], "passed")
    replay("passed", 0, [(empty, "passed"), (log, "passed")])

    # Keep both tests intact while changing the observed result of just one.
    (project / "data/server.txt").write_text("", encoding="utf-8")
    replay("failed", 1, [(empty, "passed"), (log, "aborted")])
    # The two cases exit with their respective indices in EXPECTED.
    (project / "tests/audit/count_test.ko").write_text(
        """package audit
import koven.system.exitProcess

fun testEmptyLog(): Unit { exitProcess(0) }
fun testLogFile(): Result<Unit, String> { exitProcess(1) }
""", encoding="utf-8")
    replay("failed", 1, [(empty, "exited"), (log, "exited")])
    (project / "src/audit/count.ko").write_text("package audit\nfun broken(\n", encoding="utf-8")
    raw, errors = invoke(command, root, 1)
    if raw or not any(json.loads(line).get("schema") == "koven.diagnostic"
                      for line in errors.splitlines()):
        raise ValueError("expected a language diagnostic before selection")
    decision(raw, 1, EXPECTED, "unconfirmed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/debug/kovenc")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="koven-agent-tests-") as directory:
        calibrate(args.cli.resolve(), Path(directory))
    print("Agent project test calibration passed: list, no-tests, filtered, full, failure, explicit exits, diagnostic.")


if __name__ == "__main__":
    main()
