"""Replay five bbolt command suites unchanged through the existing external process bridge."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from bolt_cases import inject


REV = "eeed89eccab9a8ebfe00e5f6f18d5bbce20148e5"
SELECT = "^Test(Buckets|Keys?|Get|Page(Item)?)Command_"
INVENTORY = "511562bf9b19550d776c62287b0b1b770099ff327063123851924bf1c2f978c3"


def run(src, exe):
    proc = subprocess.run(
        ["go", "test", "-mod=readonly", "-json", "-count=1", "-run", SELECT, "./cmd/bbolt/command"],
        cwd=src, env=dict(os.environ, KOVEN_BOLT=str(exe), KOVEN_BOLT_STAGE="0"),
        stdout=subprocess.PIPE, text=True, timeout=180)
    if proc.returncode:
        print(proc.stdout, file=sys.stderr)
        proc.check_returncode()
    tests = []
    for line in proc.stdout.splitlines():
        event = json.loads(line)
        if "Test" in event and event["Action"] in ("pass", "skip", "fail"):
            if event["Action"] != "pass":
                raise ValueError(event)
            tests.append(event["Test"])
    if hashlib.sha256("\n".join(sorted(tests)).encode()).hexdigest() != INVENTORY:
        raise ValueError(("bbolt test inventory changed", tests))
    return sorted(tests)


def replay(repo, exe):
    if subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, text=True).strip() != REV:
        raise ValueError("unexpected bbolt checkout")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        archive = subprocess.check_output(["git", "archive", REV], cwd=repo)
        subprocess.run(["tar", "-xf", "-"], cwd=root, input=archive, check=True)
        original = run(root, exe)
        inject(root)
        external = run(root, exe)
    if external != original:
        raise ValueError("bbolt original and bridge test inventories differ")
    parents = {name.rsplit("/", 1)[0] for name in original if "/" in name}
    print(len(original), "Go tests including parents,", len(original)-len(parents), "leaf tests per side")
    return {"revision": REV, "original": original, "external": external}


if __name__ == "__main__":
    report = replay(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
    Path(sys.argv[3]).write_text(json.dumps(report, indent=2) + "\n")
