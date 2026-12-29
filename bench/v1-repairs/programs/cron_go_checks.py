"""Replay only the upstream Zero and NextN tests on both sides of the CLI bridge."""
import json
from pathlib import Path
import shutil
import sys
import tempfile

from cron_cases import HERE, inject, run


TESTS = ("TestZero", "TestNextN", "TestNextN_every5min")
SELECT = "^(" + "|".join(TESTS) + ")$"


def replay(source, exe):
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp)
        root = out / "cronexpr"
        root.mkdir()
        (out / "go.mod").write_text("module github.com/aptible/supercronic\n\ngo 1.22\n")
        for path in (source / "cronexpr").glob("*.go"):
            shutil.copy(path, root)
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
