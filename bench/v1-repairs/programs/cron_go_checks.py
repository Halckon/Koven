"""Replay the pinned upstream cronexpr tests and example on both sides of the CLI bridge."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from cron_cases import HERE, inject, run


REV = "f3c366a413c50a240d91f52df125c3d5d2ad2896"
TESTS = ("TestZero", "TestNextN", "TestNextN_every5min", "TestExpressions", "TestTooManyFields",
         "TestInterval_Interval60Issue", "TestRange_OutOfOrder", "ExampleMustParse")
SELECT = "^(" + "|".join(TESTS) + ")$"


def replay(source, exe):
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp)
        root = out / "cronexpr"
        root.mkdir()
        (out / "go.mod").write_text("module github.com/aptible/supercronic\n\ngo 1.22\n")
        # Use committed sources even if the upstream worktree contains local edits.
        files = subprocess.check_output(["git", "ls-tree", "--name-only", REV+":cronexpr"], cwd=source)
        for name in files.decode().splitlines():
            if name.endswith(".go"):
                data = subprocess.check_output(["git", "show", REV+":cronexpr/"+name], cwd=source)
                (root/name).write_bytes(data)
        original = run(out, "original", exe, SELECT)
        inject(root, HERE / "fixtures/cronexpr/bridge_test.go")
        external = run(out, "external", exe, SELECT)
        return {"original": original, "external": external}


if __name__ == "__main__":
    source, candidate, output = map(Path, sys.argv[1:])
    report = replay(source.resolve(), candidate.resolve())
    output.write_text(json.dumps(report, indent=2) + "\n")
    expected = dict.fromkeys(TESTS, "pass")
    sys.exit(int(any(row["code"] or row["tests"] != expected for row in report.values())))
