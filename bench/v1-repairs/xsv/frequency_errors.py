"""Test when xsv frequency opens its destination. All files are disposable."""
import json
from hashlib import sha256
import os
from pathlib import Path
import subprocess
import sys
import tempfile


STALE = b"The CSV file was modified after the index file. Please re-create the index.\n"


def cases():
    good = b"x,y\na,1\na,1\nb,2\n"
    short = b"x,y\na,1\nb\n"
    for data in (good,short):
        yield "unknown", ["-s", "absent"], data, None, b"Selector name"
        yield "syntax", ["-s", '"bad'], data, None, b"Unclosed quote"
        yield "index", ["-s", "3"], data, None, b"Selector index"
    for flags in ([], ["-n"], ["-s", "x"], ["-s", "!"]):
        yield "short", flags, short, None, b"CSV error:"
    yield "long", [], b"x,y\r\na,b\r\nz,x,h\r\n", None, b"CSV error:"
    yield "binary", [], b"x,y\n\xff,1\nk\n", None, b"CSV error:"
    for n in (0, 3, 7):
        yield "truncated", [], good, b"X"*n, b"Invalid argument"
    yield "stale", [], good, "stale", STALE
    yield "fresh", [], good, "fresh", b""


def run(app, args, root):
    p = subprocess.run([app, *args], cwd=root, input=b"", capture_output=True, timeout=5)
    return p.returncode, p.stdout, p.stderr


def invoke(app, reference, flags, data, idx, dest, adapted=False):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        path, sidecar = root/"a.csv", root/"a.csv.idx"
        path.write_bytes(data)
        if idx in ("stale", "fresh"):
            if run(reference, ["index", "a.csv"], root) != (0, b"", b""):
                raise ValueError("upstream index creation failed")
            os.utime(path, (1000,1000))
            timestamp = 900 if idx == "stale" else 1100
            os.utime(sidecar, (timestamp,timestamp))
        elif idx is not None:
            sidecar.write_bytes(idx)
        if dest == "existing":
            (root/"out").write_bytes(b"preserve")
        args = ["frequency", "-j1", *flags, "a.csv"]
        if dest != "stdout":
            args.extend(["-o", "out"])
        if adapted:
            args.extend(["--data-time", str(path.stat().st_mtime_ns),
                         "--index-time", str(sidecar.stat().st_mtime_ns)])
        before = {f.name: f.read_bytes() for f in root.iterdir() if f.name != "out"}
        code, stdout, stderr = run(app, args, root)
        files = {f.name: f.read_bytes() for f in root.iterdir()}
        output = files.pop("out", None)
        if before != files:
            raise ValueError(("inputs changed", args))
        return code, stdout, stderr, output


def signature(result):
    return [result[0], *(sha256(stream).hexdigest() if stream is not None else None
                         for stream in result[1:])]


def check(candidate, reference, timed, output):
    rows = {}
    clean = {}
    for i, (name, flags, data, idx, reason) in enumerate(cases()):
        for dest in ("stdout", "new", "existing"):
            args = reference, flags, data, idx, dest
            want = invoke(reference, *args)
            if want[0] != int(bool(reason)) or not want[2].startswith(reason):
                raise ValueError(("unexpected reference", name, want))
            direct = invoke(candidate, *args)
            got = invoke(timed, *args, adapted=True) if name in ("stale","fresh") else direct
            key = f"{i}/{name}/{dest}"
            if got != want or (name != "stale" and direct != want):
                raise ValueError((key, want, direct, got))
            if name == "fresh":
                clean[dest] = want
            rows[key] = dict(direct=signature(direct), reference=signature(want),
                             adapted=signature(got) if idx in ("stale", "fresh") else None,
                             match=direct == want)
    # Without host timestamps, a stale but otherwise valid index is
    # indistinguishable from a fresh one. Do not mask other failures.
    for key, row in rows.items():
        if not row["match"] and row["direct"] != signature(clean[key.split("/")[-1]]):
            raise ValueError(("unexpected stale-index result", key))
    if len(rows) != 51:
        raise ValueError("incomplete frequency error inventory")
    output.write_text(json.dumps(rows, sort_keys=True, indent=2)+"\n")
    print("frequency and index checks", len(rows), "direct matches", sum(r["match"] for r in rows.values()))


if __name__ == "__main__":
    check(*(Path(a).resolve() for a in sys.argv[1:]))
