"""Check direct and host-buffered tsort against sbase, with argv[0] set to tsort.

Build with python3 -B tsort_stream_checks.py --build-buffered KOVENC OUT.
Use 'python3 -B tsort_stream_checks.py --run ./tsort-buffered [args...]' to run it.
"""
import os
import sys


def block_size(fd):
    if os.isatty(fd):
        return 0
    try:
        size = os.fstat(fd).st_blksize
    except OSError:
        return 0  # Let tsort report its normal write failure on closed stdout.
    if (sys.platform == "linux" and "CS_GNU_LIBC_VERSION" in getattr(os, "confstr_names", {})
            and os.confstr("CS_GNU_LIBC_VERSION")):
        return min(8192, size)
    return size


if __name__ == "__main__" and sys.argv[1:2] == ["--run"]:
    os.execv(sys.argv[2], ["tsort", str(block_size(1)), *sys.argv[3:]])


import argparse
from pathlib import Path
import pty
import subprocess
import tempfile


# This compiler rejected --entry buffered with this process signature.
# Change just its delegation in a private copy, keeping the normal CLI intact.
if __name__ == "__main__" and sys.argv[1:2] == ["--build-buffered"]:
    _, _, compiler, output = sys.argv
    source = Path(__file__).with_name("tsort.ko").read_text()
    entry = "fun main(args: Array<String>): Result<Unit, IoError> = "
    if source.count(entry + "sortInput(args,0,0)") != 1:
        raise ValueError("unexpected tsort main")
    with tempfile.TemporaryDirectory() as directory:
        copy = Path(directory) / "tsort.ko"
        copy.write_text(source.replace(entry + "sortInput(args,0,0)", entry + "buffered(args)"))
        subprocess.run([compiler, "build", copy, "-o", output], check=True)
    raise SystemExit(0)


from tsort_graph_checks import graphs, run


def cases():
    yield from graphs()
    yield "minimal", b"b c c b"
    yield "raw-loops", b"\xff \x80 \x80 \xff a b b a a b"
    yield "many-loops", b"".join(b"%04da %04db %04db %04da\n" % ((i,) * 4)
                                 for i in range(3100))
    for block in (4096, 16384, 32768):
        for length in (block - 1, block, block + 1):
            yield f"bytes-{length}", (b"a" * (length - 5) + b" ") * 2 + b"b c c b"


def merged(exe, data, sink, adapted):
    args = [sys.executable, "-B", __file__, "--run", exe] if adapted else ["tsort"]
    p = subprocess.run(args, executable=None if adapted else exe, input=data, stdout=sink,
                       stderr=subprocess.STDOUT, env=dict(os.environ, LC_ALL="C"), timeout=15)
    if sink == subprocess.PIPE:
        return p.returncode, p.stdout
    if isinstance(sink, int):
        return p.returncode
    sink.seek(0)
    return p.returncode, sink.read()


def capture(mode, exe, data, adapted, work):
    if mode == "pipe":
        return merged(exe, data, subprocess.PIPE, adapted)
    if mode == "file":
        with tempfile.TemporaryFile(dir=work) as sink:
            return merged(exe, data, sink, adapted)
    # Only tiny inputs here. Keep the slave open until the read on Darwin.
    master, slave = pty.openpty()
    try:
        status = merged(exe, data, slave, adapted)
        os.set_blocking(master, False)
        out = bytearray()
        try:
            while part := os.read(master, 4096):
                out.extend(part)
        except BlockingIOError:
            pass
        return status, bytes(out)
    finally:
        os.close(slave)
        os.close(master)


def check(exe, sbase, buffered, baseline, work):
    if baseline and any(baseline.samefile(app) for app in (exe, sbase, buffered) if app):
        raise ValueError("baseline must be an independent build")
    if exe.samefile(sbase) or (buffered and (buffered.samefile(exe) or buffered.samefile(sbase))):
        raise ValueError("expected distinct binaries")
    results = {}

    def record(mode, name, ok):
        results.setdefault(mode, []).append((name, ok))

    for count, (name, data) in enumerate(cases(), 1):
        status, out, err = run(sbase, [], data)
        if status not in (0, 1, 2) or (status == 2) != (name == "odd"):
            raise ValueError((name, "unexpected sbase exit", status))
        if count > 12 and (status != 1 or not out or b"loop detected" not in err):
            raise ValueError((name, "upstream loop missing"))
        record("separate", name, run(exe, [], data) == (status, out, err))
        target = work / name
        result = run(exe, ["--bytes-to", target], data)
        observed = target.read_bytes() if target.is_file() else None
        record("bytes-to", name, result == (status, b"", err) and observed == (None if status == 2 else out))
        modes = ["pipe", "file"]
        if name in ("minimal", "raw-loops", "mixed", "odd"):
            modes.append("pty")
        for mode in modes:
            expected = capture(mode, sbase, data, False, work)
            if expected[0] != status or (not expected[1] and (out or err)):
                raise ValueError((name, mode, "upstream result missing"))
            direct = capture(mode, exe, data, False, work)
            record("direct-" + mode, name, direct == expected)
            if direct[0] != status or (status != 1 and direct[1] != expected[1]):
                raise ValueError((name, mode, "unexpected direct result"))
            # Only accept an existing interleaving if the previous CLI produced
            # exactly the same bytes, including the order of vertices and errors.
            if direct != expected and (not baseline or direct != capture(mode, baseline, data, False, work)):
                raise ValueError((name, mode, "new direct output difference"))
            if buffered:
                actual = capture(mode, buffered, data, True, work)
                record("host-" + mode, name, actual == expected)
    if count != 24:
        raise ValueError("incomplete graph inventory")
    failed = False
    for mode, rows in results.items():
        mismatches = [name for name, ok in rows if not ok]
        print(mode, len(rows) - len(mismatches), "/", len(rows), *mismatches)
        if mismatches and not (buffered and mode in ("direct-pipe", "direct-file")):
            failed = True
    return int(failed)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("sbase", type=Path)
    parser.add_argument("--buffered", type=Path)
    parser.add_argument("--baseline", type=Path, help="previous unbuffered tsort binary")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        raise SystemExit(check(args.executable.resolve(), args.sbase.resolve(),
                               args.buffered.resolve() if args.buffered else None,
                               args.baseline.resolve() if args.baseline else None, Path(folder)))
