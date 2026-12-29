"""Check raw fftutil input/output, frame boundaries and upstream numerical quality."""
from pathlib import Path
import itertools
import json
import math
import os
import struct
import subprocess
import sys
import tempfile


def invoke(exe, args, data, cwd):
    proc = subprocess.run([exe, *args], input=data, capture_output=True, cwd=cwd, timeout=10)
    return proc.returncode, proc.stdout, proc.stderr


def compare(data, ref):
    if len(data) != len(ref) or len(data) % 4:
        return False
    values = struct.unpack(f"<{len(ref)//4}f", ref)
    actual = struct.unpack(f"<{len(data)//4}f", data)
    error = sum((x-y)**2 for x, y in zip(actual, values))
    signal = sum(v*v for v in values)
    return math.isfinite(error) and error <= signal*1e-9


def streams(app, ref, root):
    rows = []

    def check(args, raw, mode="pipe"):
        src, dst = root/"in.bin", root/"out.bin"
        path = {"pipe": [], "file": [src], "explicit": [src, "-"],
                "target": ["-", dst], "both": [src, dst], "dash": ["-", "-"]}[mode]
        if src in path:
            src.write_bytes(raw)
        results = []
        for exe in (ref, app):
            if dst.exists():
                dst.unlink()
            status, out, err = invoke(exe, [*args, *path], b"" if src in path else raw, root)
            if dst in path:
                if out or not dst.exists():
                    status = -1
                else:
                    out = dst.read_bytes()
            results.append((status, out, err))
        a, b = results
        if a[0]:
            raise ValueError(("unexpected fftutil error", args, mode, a[0], a[2]))
        ok = a[0] == b[0] and a[2] == b[2] and compare(b[1], a[1]) and not (root/"-").exists()
        rows.append(dict(flags=args, io=mode, size=len(raw), expected=len(a[1]), actual=len(b[1]),
                         diagnosis=a[2].decode(), match=ok))
        if (root/"-").exists():
            (root/"-").unlink()
        return a[1]

    def samples(n):
        return b"".join(struct.pack("<f", ((i*17+5) % 31-15)/16) for i in range(n))

    for dim, real in itertools.product(((4,), (3, 4), (3, 2, 6)), (False, True)):
        args = ["-n", ",".join(map(str, dim))] + (["-R"] if real else [])
        raw = samples(math.prod(dim)*(1 if real else 2)*2)
        spectrum = check([("-Rn" if real else "-n")+args[1], "--"], raw)
        for inverse in (False, True):
            flags = args + (["-i"] if inverse else [])
            frame = spectrum if inverse else raw
            for mode in ("file", "explicit", "both", "dash", "target"):
                check(flags, frame, mode)
            for tail in (b"", b"ab", b"abcd", b"abcdefgh"):
                check(flags, frame+tail)
    for args in ([], ["-n1024"], ["-n","16","-n","1024"]):
        check(args, samples(2048))
    for flags in (["-n", "4"], ["-n", "4", "-R"]):
        for size in (0, 1, 3, 4, 7, 8):
            check(flags, bytes(size))
    for flags in (["-iR", "-n4"], ["-iRn4"], ["-Rn", "4"]):
        check(flags, samples(12))
    return rows


def finite_outputs(app, root):
    # Preserve the survey's finite binary32 boundary even when only the
    # ties-to-even mantissa carry would take the result to infinity.
    for sign in (0, 0x80000000):
        largest = sign | 0x7f7fffff
        for step in (0x72ffffff, 0x73000000, 0x73800000):
            data = struct.pack("<4I", largest, 0, sign | step, 0)
            expected = ((0, struct.pack("<4I", largest, 0, largest, 0), b"")
                        if step < 0x73000000 else (2, b"", b""))
            if invoke(app, ["-n2"], data, root) != expected:
                raise ValueError(("binary32 overflow boundary", hex(sign), hex(step)))


def destinations(app):
    # Reject links even if the requested spelling differs on a folding filesystem.
    for name in ("-i", "-R", "-n4", "existing", "same", "hard", "soft", "dangling",
                 "short-same", "short-existing", "empty-existing"):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            src = root/"input"
            src.write_bytes(bytes(8 if name.startswith("short") else 32))
            dst = src if name.endswith("same") else root/name
            if name.endswith("existing"):
                dst.write_bytes(b"" if name.startswith("empty") else b"keep")
            elif name == "hard":
                os.link(src, dst)
            elif name in ("soft", "dangling"):
                dst.symlink_to(src if name == "soft" else root/"missing")

            def snapshot():
                return {f.name: os.readlink(f) if f.is_symlink() else f.read_bytes() for f in root.iterdir()}

            before = snapshot()
            code, out, _ = invoke(app, ["-n", "4", src.name, dst.name], b"", root)
            if code != 2 or out or before != snapshot():
                raise ValueError(("unsafe output", name, code))
            if name.startswith("-"):
                code, out, err = invoke(app, ["-n4", "--", src.name, dst.name], b"", root)
                if (code, out, err) != (0, b"", b"") or dst.read_bytes() != bytes(32):
                    raise ValueError(("explicit filename after --", name))
    for link, name in (("ABC", "abc"), ("é", "e\u0301"), ("other", "new")):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            path = root/link
            path.symlink_to("missing")
            code, out, _ = invoke(app, ["-n4", "-", name], bytes(32), root)
            if code != 2 or out or list(root.iterdir()) != [path] or os.readlink(path) != "missing":
                raise ValueError(("link in output directory", name))


if __name__ == "__main__":
    app = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as temp:
        rows = streams(app, Path(sys.argv[2]).resolve(), Path(temp))
    Path(sys.argv[3]).write_text(json.dumps(rows, indent=2) + "\n")
    print(sum(row["match"] for row in rows), "/", len(rows))
    if len(rows) != 132 or not all(r["match"] for r in rows):
        sys.exit(1)
    with tempfile.TemporaryDirectory() as temp:
        finite_outputs(app, Path(temp))
    destinations(app)
    print("6 finite boundaries, 14 destination refusals and 3 explicit filenames passed")
