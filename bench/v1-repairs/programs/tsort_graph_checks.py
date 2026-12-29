"""Compare graph order, raw loop diagnostics and exits with a local sbase tsort."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile


def graphs():
    yield "duplicates", b"z z a z a b a z b z z z a b"
    yield "self", b"d d b b b b a a c c"
    yield "mixed", b"x y a b b c c d d b b e e b"
    yield "odd", b"a b a b b a a"
    yield "raw", b"\xff\x00drop a\n\x80 \x80 a a \xff \xff \x80"
    yield "cycle", b"z q q z a b a c b a c a a c c b b c"
    yield "join", b"r z a z b z r y a y y x z x a y b y"
    yield "reverse", b"".join(b"root %03d\n" % i for i in reversed(range(257)))
    yield "chain", b"".join(b"%04d %04d\n" % (i, i + 1) for i in reversed(range(1024)))
    yield "dense", b"".join(b"%02d %02d\n" % (a, b)
                            for b in reversed(range(48)) for a in range(48)) * 2
    yield "dag", b"".join(b"%03d %03d\n" % (a, b)
                          for a in reversed(range(256)) for b in range(a+1, 256))
    yield "repeat", b"root z root b b z root a a z root b z z\n" * 8192


def run(exe, flags, data):
    p = subprocess.run(["tsort", *flags], executable=exe, input=data, capture_output=True,
                       env=dict(os.environ, LC_ALL="C"), timeout=15)
    return p.returncode, p.stdout, p.stderr


def check(exe, sbase, folder):
    count = 0
    for name, data in graphs():
        expected = run(sbase, [], data)
        code, out, err = expected
        if code not in (0, 1, 2) or (code == 2) != (name == "odd"):
            raise ValueError((name, "unexpected sbase exit", code))
        if run(exe, [], data) != expected:
            raise ValueError((name, "stdout, stderr or status mismatch"))
        target = folder / name
        result = run(exe, ["--bytes-to", target], data)
        observed = target.read_bytes() if target.is_file() else None
        if result != (code, b"", err) or observed != (None if code == 2 else out):
            raise ValueError((name, "file output, stderr or status mismatch"))
        count += 1
    if count != 12:
        raise ValueError("graph inventory")
    print(exe.name, count, "graphs matched sbase on stdout and file output")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("sbase", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        check(args.executable.resolve(), args.sbase.resolve(), Path(folder))
