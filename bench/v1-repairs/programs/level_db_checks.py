"""Compare a closed LevelDB snapshot to the native iterator on an independent copy."""
from hashlib import sha256
import json
from pathlib import Path
import stat
import subprocess
import sys
import tempfile


# Expected user keys, physical tables, nonempty WALs, total WALs. These checks
# catch accidental loss of coverage if the upstream fixture layout changes.
CASES = {
    "empty": (0, 0, 0, 1),
    "wal": (2, 0, 1, 1),
    "table": (3, 1, 0, 1),
    "rounds": (2, 1, 1, 1),
    "multi": (240, 3, 1, 1),
    "binary": (4, 1, 1, 1),
    "long": (6, 1, 1, 1),
    "unrelated": (2, 0, 1, 1),
    "stale-table": (1, 2, 0, 1),
    "stale-wal": (1, 1, 1, 2),
}


def snapshot(root):
    # LevelDB creates a flat directory. Any new directory or symlink also fails.
    entries = {}
    for path in [root, *root.iterdir()]:
        st = path.lstat()
        if path == root and stat.S_ISDIR(st.st_mode):
            digest = None
        elif path != root and stat.S_ISREG(st.st_mode):
            digest = sha256(path.read_bytes()).hexdigest()
        else:
            raise ValueError(f"unexpected file type: {path.name}")
        entries[path.name] = (st.st_mode, st.st_ino, st.st_nlink, st.st_size,
                              st.st_mtime_ns, st.st_ctime_ns, digest)
    return entries


def check_case(helper, exe, case, root):
    ref = subprocess.run([helper, case, root], capture_output=True, timeout=30, check=True)
    if ref.stderr:
        raise ValueError((case, ref.stderr[:160]))
    db = root / "input"
    tables = sorted(db.glob("*.ldb"))
    logs = sorted(db.glob("*.log"))
    nonempty = sum(path.stat().st_size > 0 for path in logs)
    rows = ref.stdout.count(b"\n")
    layout = rows, len(tables), nonempty, len(logs)
    if layout != CASES[case]:
        raise ValueError((case, "unexpected upstream fixture", layout))
    if case.startswith("stale-"):
        obsolete = (tables if case == "stale-table" else logs)[0]
        if (root / "oracle" / obsolete.name).exists() or ref.stdout != b"6b657074=7374696c6c2068657265\n":
            raise ValueError((case, "obsolete file was not discarded"))
    before = snapshot(db)
    got = subprocess.run([exe, db], capture_output=True, timeout=30)
    after = snapshot(db)
    changed = sorted(k for k in before.keys() | after.keys() if before.get(k) != after.get(k))
    passed = got.returncode == 0 and not got.stderr and got.stdout == ref.stdout and not changed
    return dict(passed=passed, rows=rows, tables=len(tables), logs=len(logs), nonempty_logs=nonempty,
                bytes=len(ref.stdout), expected=sha256(ref.stdout).hexdigest(),
                actual=sha256(got.stdout).hexdigest(), status=got.returncode,
                stderr=got.stderr[:160].decode(errors="replace"), changed=changed)


def main():
    if len(sys.argv) != 4:
        raise SystemExit("usage: db_checks.py HELPER KOVEN REPORT.json")
    helper, exe, report = map(Path, sys.argv[1:])
    with tempfile.TemporaryDirectory(dir=report.resolve().parent) as tmp:
        results = {case: check_case(helper.resolve(), exe.resolve(), case, Path(tmp) / case)
                   for case in CASES}
    with report.open("x") as stream:
        json.dump(results, stream, indent=2, sort_keys=True)
        stream.write("\n")
    failed = [name for name, row in results.items() if not row["passed"]]
    print(f"LevelDB snapshots passed {len(results)-len(failed)}/{len(results)}")
    if failed:
        raise SystemExit("failed: " + ", ".join(failed))


if __name__ == "__main__":
    main()
