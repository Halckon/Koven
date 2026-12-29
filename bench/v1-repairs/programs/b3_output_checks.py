"""Compare b3sum CLI output with the reference, including an idle stdin pipe."""
from itertools import permutations, product
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def output_cases():
    payload = bytes(range(256)) * 5
    for source, options in product(([], ["-"], ["file"]), (
        [], ["--no-mmap"], ["--tag"], ["--no-names"], ["--length=0"],
        ["--length", "99"], ["--seek=1", "-l", "99"], ["--seek", "99", "--length=1"],
        ["-l1"], ["-l=1"], ["-l0", "--seek", "1"], ["--seek=1", "-l=99"],
    )):
        yield ["--raw", *options, *source], payload, 0
    yield ["--raw", "--", "-dash"], payload, 0
    for args in (["--derive-key", "-", "file"], ["--derive-key=", "-"],
                 ["--derive-key=--check", "file"], ["--derive-key", "ctx", "--", "--check"],
                 ["--", "--derive-key"]):
        yield ["--raw", *args], payload, 0
    yield ["--raw", "--keyed", "-"], bytes(range(32)), 1
    for name in ("-l1", "-l=1", "--length=1", "--seek=1"):
        yield ["--raw", "-l2", "--seek=2", "--", name], payload, 0
    yield ["--raw", "--length=1", "--length=2", "file"], payload, 2
    yield ["--raw", "file", "-l1", "-l=2"], payload, 2
    yield ["--raw"], b"", 0
    yield ["--raw", "--length=65537", "-"], bytes(range(256)) * 256 + b"\0", 0
    for flags in permutations(["--raw", "--keyed"]):
        yield [*flags, "file"], bytes(range(32)), 0
    for files in (["file", "file"], ["-", "-"], ["missing"]):
        yield ["--raw", *files], b"", 1
    for args in (["--raw", "--check"], ["--check", "--raw"], ["--raw", "-c", "file"],
                 ["-c", "--raw", "file"], ["--raw", "--raw"]):
        yield args, b"", 2


def idle_cases():
    # A missing context must not consume an option or trigger a stdin read.
    for tail in ([], ["--check"], ["--keyed", "file"], ["--", "file"], ["-l1"]):
        yield ["--raw", "--derive-key", *tail], 2
    # The first conflicting option determines the diagnostic and usage order.
    for args in (
        ["--raw", "--check", "-l1"], ["--check", "-l32"], ["-l=32", "-c"],
        ["--check", "--raw", "--length=32", "--seek=1", "file"],
        ["--seek=1", "--raw", "-c", "-l1", "--", "--check"],
        ["--check", "--raw", "--derive-key=a"], ["--derive-key=a", "--check", "--raw"],
        ["--raw", "--keyed", "--derive-key=a"], ["--raw", "--derive-key=a", "--keyed"],
        ["--keyed", "-l32", "--raw"], ["--no-mmap", "--check", "--tag", "--raw"],
    ):
        yield args, 2
    # Duplicates must fail before either data or key reads, even for default values.
    for first, second in (
        (["--length=1"], ["-l", "2"]), (["-l=32"], ["--length", "1"]),
        (["-l", "1"], ["-l2"]), (["-l1"], ["-l=2"]),
        (["--seek=1"], ["--seek=2"]), (["--seek", "0"], ["--seek=1"]),
    ):
        yield ["--raw", *first, *second], 2
        yield ["--raw", "--keyed", *first, *second, "file"], 2
    for flag in ("--tag", "--no-names", "--no-mmap", "--quiet"):
        yield ["--raw", flag, flag], 2
    yield ["--raw", "--keyed", "--keyed", "file"], 2
    yield ["--raw", "-c", "--check"], 2
    yield ["--raw", "--derive-key", "a", "--derive-key", "b"], 2
    for option in ("--length", "-l", "--seek"):
        yield ["--raw", option, "--", "file"], 2
        yield ["--raw", option], 2
        yield ["--raw", option + "="], 2
    yield ["--raw", "-lx"], 2
    for flags in permutations(["--check", "--keyed", "--raw"]):
        for files in ([], ["file"]):
            yield [*flags, *files], 2
    yield ["--raw", "--keyed", "file", "file"], 1
    yield ["--raw", "--keyed"], 2
    yield ["--keyed", "--raw"], 2
    yield ["--raw", "--keyed", "--raw"], 2


def run(app, args, root, data=b"", stdin=None, stdout=subprocess.PIPE):
    try:
        p = subprocess.run([app, *args], cwd=root, input=data if stdin is None else None,
                           stdin=stdin, stdout=stdout, stderr=subprocess.PIPE,
                           timeout=5 if stdin is None else 1)
    except subprocess.TimeoutExpired:
        print("timeout", app, args, file=sys.stderr)
        return "timeout", b"", b""
    return p.returncode, p.stdout, p.stderr


def checks(candidate, reference, root, idle):
    source = root / "file"
    content = bytes(range(256))
    source.write_bytes(content)
    for name in ("-dash", "-l1", "-l=1", "--length=1", "--seek=1", "--check", "--derive-key"):
        (root / name).write_bytes(content)
    dest = root / "existing"
    prefix = b"old\0\xff"
    for args, data, status in output_cases():
        expected = run(reference, args, root, data)
        rc, out, err = expected
        if rc != status or (status and (out or not err)) or (not status and err):
            raise RuntimeError(f"unexpected reference result for {args}: {rc} {err!r}")
        yield "pipe", args, run(candidate, args, root, data) == expected
        dest.write_bytes(prefix)
        with dest.open("ab") as stream:
            result = run(candidate, args, root, data, stdout=stream)
        yield "append", args, result == (rc, None, err) and dest.read_bytes() == prefix + out

    # A nonzero --seek must verify the corresponding record, never the default one.
    for offset, supplied in product((0, 1), repeat=2):
        code, record, err = run(reference, [f"--seek={supplied}", "file"], root)
        args = ["--check", f"--seek={offset}"]
        expected = run(reference, args, root, record)
        if code or err or not record or expected[0] != int(offset != supplied):
            raise RuntimeError(("reference record", offset, supplied, expected))
        yield "seek-check", [*args, supplied], run(candidate, args, root, record) == expected

    for args, status in idle_cases():
        expected = run(reference, args, root, stdin=idle)
        if expected[0] != status or expected[1] or not expected[2]:
            raise RuntimeError(f"unexpected reference result for {args}: {expected}")
        yield "idle", args, run(candidate, args, root, stdin=idle) == expected

    # --raw-to is local. Reject conflicting destinations without modifying the input.
    missing = b"b3sum: Missing raw output destination\n"
    conflict = b"b3sum: Conflicting raw output destinations\n"
    for args, message in (
        (["--raw-to", "", "file"], missing),
        (["--raw", "--raw-to", "", "file"], missing),
        (["--raw-to", "file", "--raw", "file"], conflict),
        (["--raw", "--raw-to", "file", "file"], conflict),
    ):
        result = run(candidate, args, root, stdin=idle)
        yield "reject", args, result == (1, b"", message) and source.read_bytes() == content
    args = ["--raw-to", dest.name, "file"]
    dest.write_bytes(prefix)
    rc, out, err = run(reference, ["--raw", "file"], root)
    result = run(candidate, args, root)
    yield "raw-to", args, rc == 0 and not err and result == (0, b"", b"") and dest.read_bytes() == out


def main(candidate, reference):
    passed = total = 0
    # The writer stays open without sending data or EOF until all children exit.
    reader, writer = os.pipe()
    with os.fdopen(reader, "rb") as idle, os.fdopen(writer, "wb"), tempfile.TemporaryDirectory() as d:
        for kind, args, ok in checks(candidate, reference, Path(d), idle):
            total += 1
            if ok:
                passed += 1
            else:
                print(kind, args, file=sys.stderr)
    print(f"b3sum output {passed}/{total}")
    return int(passed != total or total != 192)


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("usage: b3_output_checks.py candidate reference")
    sys.exit(main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()))
