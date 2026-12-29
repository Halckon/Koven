"""Compare a Koven tsort with sbase under the same argv[0] and LC_ALL=C.

Run: python3 -B tsort_paths.py SBASE KOVEN REPORT_JSON
Direct and --bytes-to results are checked separately. Host limits are recorded
outside the strict cases and never included in the passing totals.
"""
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
from tempfile import TemporaryDirectory


def cases(work):
    for args in ([], ["-"], ["--"], ["--", "-"], ["input"], ["--", "input"],
                 ["--", "-x"], ["--", "--"], ["--", "--bytes-to"], ["dir/雪"],
                 ["link-file"], ["odd"], ["cycle"]):
        yield "input", args
    for args in (["-x"], ["--help"], ["---"], ["-12"], ["--bytes-to"], ["-", "-"],
                 ["input", "--"], ["missing", "input"], ["--", "input", "-x"]):
        yield "usage", args
    for name in (".", "empty", "dir", "dir/", "dir/.", "dir/..", "link-dir"):
        yield "directory", [name]
    for name in ("", "missing", "missing/input/child", "dir/input/child",
                 "missing/../input/child", "empty/child", "dangling/child"):
        yield "missing", [name]
    # The FIFO only occurs in parent position. No fixture opens it for reading.
    for name in ("input/", "input/child", "input//child", "./input/./child",
                 "input/../child", "input/sub/child", "dir/雪/child", "link-dir/雪/child",
                 "fifo/child", str(work / "dir/雪/child")):
        yield "non-directory", [name]
    yield "non-directory", ["--", "-x/child"]
    for args in ([], ["-"], ["--", "-"], ["/dev/stdin"]):
        yield "directory-stdin", args
    for name in ("link-file/child", "INPUT/child", "e\u0301/child", "loop", "x"*257):
        yield "host", [name]


def directory_stdin(name, exe, cwd, args):
    fd = os.open(cwd, os.O_RDONLY)
    try:
        result = subprocess.run([name, *args], executable=exe, cwd=cwd, stdin=fd,
                                capture_output=True, timeout=5, env=dict(os.environ, LC_ALL="C"))
        return result.returncode, result.stdout, result.stderr
    finally:
        os.close(fd)


def run(exe, cwd, args, group):
    if group == "directory-stdin":
        return directory_stdin("tsort", exe, cwd, args)
    p = subprocess.run(["tsort", *args], executable=exe, cwd=cwd,
                       input=b"z a", capture_output=True, env=dict(os.environ, LC_ALL="C"), timeout=5)
    return p.returncode, p.stdout, p.stderr


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def fixtures(work):
    (work / "empty").mkdir()
    (work / "dir").mkdir()
    for name in ("input", "dir/雪", "-x", "--", "--bytes-to", "é"):
        (work / name).write_bytes(b"b c")
    (work / "odd").write_bytes(b"single")
    (work / "cycle").write_bytes(b"\xff a a \xff")
    for name, target in (("link-dir", "dir"), ("link-file", "input"),
                         ("dangling", "missing"), ("loop", "loop")):
        (work / name).symlink_to(target)
    os.mkfifo(work / "fifo")


def check(original, candidate, report):
    binaries = digest(original), digest(candidate)
    if binaries[0] == binaries[1]:
        raise ValueError("expected distinct binaries")
    rows = []
    with TemporaryDirectory(dir=report.parent) as temp:
        work = Path(temp)
        fixtures(work)
        for index, (group, args) in enumerate(cases(work)):
            ref = run(original, work, args, group)
            code, out, err = ref
            if code not in (0, 1, 2) or (group != "input" and (code != 2 or out or not err)):
                raise ValueError(("unexpected upstream result", group, args, ref))
            direct = run(candidate, work, args, group)
            target = work / str(index)
            adapted = run(candidate, work, ["--bytes-to", target, *args], group)
            data = target.read_bytes() if target.is_file() else None
            if group == "host":
                # Only tolerate the two known diagnostic fallbacks, never a
                # process failure or a write of partial bytes on input error.
                fallback = "No such file or directory" if "/" in args[0] else "file operation failed"
                limit = (2, b"", f"tsort: fopen {args[0]}: {fallback}\n".encode())
                if direct not in (ref, limit) or adapted != direct or data is not None:
                    raise ValueError(("unexpected host result", args, ref, direct, adapted, data))
            rows.append(dict(group=group, args=args, reference=repr(ref), direct=repr(direct),
                             adapted=repr(adapted), output=repr(data), direct_ok=direct == ref,
                             adapted_ok=adapted == (code, b"", err) and data == (None if code == 2 else out)))
    if binaries != (digest(original), digest(candidate)):
        raise ValueError("executable changed during replay")
    if len(rows) != 56:
        raise ValueError("incomplete inventory")
    with report.open("x") as f:
        json.dump(dict(system=platform.system(), machine=platform.machine(), driver=digest(Path(__file__)),
                       original=binaries[0], candidate=binaries[1], cases=rows), f, ensure_ascii=False, indent=2)
        f.write("\n")
    for group in dict.fromkeys(row["group"] for row in rows):
        cases_in_group = [r for r in rows if r["group"] == group]
        print(group, len(cases_in_group), "direct", sum(r["direct_ok"] for r in cases_in_group),
              "adapted", sum(r["adapted_ok"] for r in cases_in_group))
    return int(any(not (r["direct_ok"] and r["adapted_ok"]) for r in rows if r["group"] != "host"))


if __name__ == "__main__":
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
