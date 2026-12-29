"""Check Go simple.go against countwords.run. Only ties may be reordered."""
import argparse
from hashlib import sha256
from itertools import groupby
import json
import os
from pathlib import Path
import subprocess
import sys

REV = "d8c5cf3af2f58f4ca8b4f6d59cfd3329f815c453"
TOO_LONG = (1, b"", b"bufio.Scanner: token too long\n")


def ties(out):
    # Python str.split() treats U+001C..U+001F as whitespace. Go keeps them.
    groups = groupby(out.splitlines(keepends=True), lambda line: line.rpartition(b" ")[2])
    return b"".join(line for _, group in groups for line in sorted(group))


def original(base):
    for name in ("small.txt", "no_end_newline.txt"):
        yield name, (base / name).read_bytes(), False
    for end in (b" ", b"\t", "\u3000".encode(), b""):
        for n in range(65532, 65537):
            yield f"{n}-{end.hex()}", b"X" * n + end, n + len(end) > 65536 or n >= 65536


def extra():
    yield "empty", b"", False
    # The Scanner limit applies to the pending word, not skipped whitespace.
    yield "long-space", b" " * 65537 + b"B b", False
    yield "long-unicode-space", "\u3000".encode() * 21846 + b"x X", False
    yield "ties", b"z b Z y b X x Y a a A f g h d d", False
    yield "nul", b"\0a \0A \0b x\0y X\0Y x\0z", False
    yield "controls", b"x\x1cy \x1dy a\x1eb A\x1eB c\x1f", False
    yield "replacement", b"\xff \xef\xbf\xbd \x80 \xc0\xaf \xed\xa0\x80 \xf4\x90\x80\x80 \xe2\x82", False
    yield "fold", "İ i ı Σ σ ς ǅ ǆ ẞ ß SS K K 𐐀 𐐨".encode(), False
    yield "joiners", "a\u0085b A\u2060B a\u200bb a\ufeffb A\u2007b".encode(), False
    for n in range(65533, 65536):
        yield f"two-byte-separator-{n}", b"first " + b"x" * n + b"\xc2\xa0z", n + 2 > 65536
    for n in (65535, 65536):
        yield f"malformed-{n}", b"\xff" * n, n == 65536
        yield f"non-bmp-{n}", b"x" * (n - 4) + "😀".encode(), n == 65536
    # Group into words so every scalar passes through the scanner without
    # introducing a million distinct keys or exceeding the token limit.
    scalars = "".join(chr(i) for i in range(0x110000) if not 0xD800 <= i <= 0xDFFF)
    yield "scalars", b" ".join(scalars[i:i + 8192].encode() for i in range(0, len(scalars), 8192)), False
    yield "byte-pairs", b" ".join(i.to_bytes(2, "big") for i in range(65536)), False


def run(exe, data):
    p = subprocess.run([exe], input=data, capture_output=True, timeout=180)
    return p.returncode, p.stdout, p.stderr


def directory_input(exe, directory):
    fd = os.open(directory, os.O_RDONLY)
    try:
        p = subprocess.run([exe], stdin=fd, capture_output=True, timeout=5)
        return p.returncode, p.stdout, p.stderr
    finally:
        os.close(fd)


def open_pipe(exe):
    # Do not send EOF until the scanner has had time to report its error.
    with subprocess.Popen([exe], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as p:
        # communicate() bounds the write as well as the wait. Its closing stdin
        # must not signal EOF before the first observation.
        with os.fdopen(os.dup(p.stdin.fileno()), "wb"):
            try:
                out, err = p.communicate(b"x" * 65536, timeout=2)
                return "before EOF", (p.returncode, out, err)
            except subprocess.TimeoutExpired:
                phase = "after EOF"
        try:
            out, err = p.communicate(timeout=5)
        except subprocess.TimeoutExpired:
            p.kill()
            p.communicate()
            raise
        return phase, (p.returncode, out, err)


def check(args):
    args.candidate = args.candidate.resolve()
    base = args.upstream / "countwords"
    ref = args.upstream / "bin/countwords"
    if subprocess.check_output(["git", "-C", base, "rev-parse", "HEAD"], text=True).strip() != REV:
        raise ValueError("wrong countwords checkout")
    subprocess.run(["git", "-C", base, "diff", "--quiet", "HEAD", "--", "simple.go", "normalize.py",
                    "small.txt", "no_end_newline.txt", "kjvbible.txt", "output.txt"], check=True)
    legacy = json.loads(args.receipt.read_bytes()) if args.receipt else None
    if legacy is not None and (legacy["upstream"] != REV or legacy["reference"] != sha256(ref.read_bytes()).hexdigest()
                   or len(legacy["small"]) != 22):
        raise ValueError("reference changed since the prior replay")
    failures = 0
    for label, cases, count in (("original", original(base), 22), ("extra", extra(), 18)):
        passed = 0
        for total, (name, data, invalid) in enumerate(cases, 1):
            code, out, err = run(ref, data)
            if (invalid and (code, out, err) != TOO_LONG) or (not invalid and (code or err)):
                raise ValueError(("unexpected Go result", name, code, err))
            expected = (code, ties(out), err)
            if label == "original" and legacy is not None:
                item = legacy["small"][name]
                if (item["input"] != sha256(data).hexdigest() or
                        item["reference"] != [code, sha256(expected[1]).hexdigest(), err.decode()]):
                    raise ValueError(("prior case changed", name))
            rc, raw, errors = run(args.candidate, data)
            if (rc, ties(raw), errors) == expected:
                passed += 1
            else:
                print("mismatch", name, rc, errors[:100])
        if total != count:
            raise ValueError(("case inventory", label, total))
        print(label, passed, "/", total)
        failures += total - passed
    expected = directory_input(ref, base)
    if expected != (1, b"", b"read /dev/stdin: is a directory\n"):
        raise ValueError("unexpected Go directory input result")
    actual = directory_input(args.candidate, base)
    print("directory stdin", actual == expected)
    failures += actual != expected
    if args.corpus:
        data = (base / "kjvbible.txt").read_bytes() * 10
        golden = (base / "output.txt").read_bytes()
        if legacy is not None and (legacy["input"] != sha256(data).hexdigest() or
                       legacy["output"] != sha256(golden).hexdigest()):
            raise ValueError("corpus changed")
        for exe in (ref, args.candidate):
            code, out, err = run(exe, data)
            normal = subprocess.run([sys.executable, base / "normalize.py"], input=out,
                                    check=True, capture_output=True, timeout=30).stdout
            if (code, normal, err) != (0, golden, b"") or ties(out) != golden:
                raise ValueError(("10x corpus mismatch", exe))
        print("10x Go and Koven", golden.count(b"\n"), "lines", sha256(golden).hexdigest())
    if args.limits:
        if open_pipe(ref) != ("before EOF", TOO_LONG):
            raise ValueError("unexpected Go open pipe result")
        phase, result = open_pipe(args.candidate)
        print("open pipe Go before EOF, Koven", phase, result)
        failures += (phase, result) != ("before EOF", TOO_LONG)
        data = b" " * (64 * 1024 * 1024) + b"A A"
        if run(ref, data) != (0, b"a 2\n", b""):
            raise ValueError("unexpected Go large input result")
        actual = run(args.candidate, data)
        print("64 MiB + 3 Go exit 0, Koven", actual[0], actual[1][:80], actual[2][:80])
        failures += actual != (0, b"a 2\n", b"")
    return int(bool(failures))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("upstream", type=Path)
    parser.add_argument("--receipt", type=Path, help="check the previous corpus.json identities")
    parser.add_argument("--corpus", action="store_true", help="verify both programs against output.txt")
    parser.add_argument("--limits", action="store_true", help="also require early rejection and >64 MiB support")
    sys.exit(check(parser.parse_args()))
