"""Check sbase numeric keys using the C locale, including check diagnostics."""
import argparse
import os
from pathlib import Path
import subprocess


def pairs():
    for spelling, decimal in (
        ("0x1p-1075", "0"),
        ("0x1.01p-1075", "5e-324"),
        ("-0X1.3P-1075ms", "-5e-324"),
        ("0x1.5p-1075", "5e-324"),
        ("0x1.8p-1074", "1e-323"),
        ("0x1.00000000000008p0", "1"),
        ("0x1.00000000000008001p0", "1.0000000000000002"),
        ("0x1.00000000000018p0", "1.0000000000000004"),
        ("0x1" + "0"*300 + "p-1200", "1"),
        ("0x." + "0"*300 + "1p1204", "1"),
        ("0x0p99999999999999999", "0"),
        ("0x1p99999999999999999", "inf"),
        ("0x1p-99999999999999999", "0"),
        ("0x1.fffffffffffffp1023", "1.7976931348623157e308"),
        ("0x1.fffffffffffff8p1023", "inf"),
        ("0x1p+", "1"),
    ):
        yield spelling.encode()+b"\n", decimal.encode()+b"\n"


def cases():
    for prefix in ("\u00a0", "\u2003", "\u202f", "\u3000", "\t\u0085"):
        row = prefix.encode() + b"5\n"
        yield ["-n"], b"1\n" + row, (0, row + b"1\n", b"")
        yield ["-nr"], row + b"1\n", (0, b"1\n" + row, b"")
        yield ["-nu"], row + row + b"1\n", (0, row + b"1\n", b"")
        yield ["-ncu"], b"0\n" + row, (1, b"", b"sort: disorder <stdin>: " + row)
        yield ["-nC"], b"1\n" + row, (1, b"", b"")
        yield ["-t:", "-k2,2n"], b"a:1\nb:" + row, (0, b"b:" + row + b"a:1\n", b"")
    for value in (b"+3.5e1kg", b"-4", b"0x8p-1", b"+INF", b"-infinity"):
        row = b" \t\v\f\r" + value + b"\n"
        expected = row + b"0\n" if value.startswith(b"-") else b"0\n" + row
        yield ["-n"], row + b"0\n", (0, expected, b"")
    yield ["-nCu"], b"0\n \t\v\f\r\n", (1, b"", b"")
    # A strictly increasing control rules out collapsing all subnormals to zero.
    yield ["-nCu"], b"0\n0x1.01p-1075\n0x1.8p-1074\n0x1.fffffffffffffp1023\n0x1.fffffffffffff8p1023\n", (0, b"", b"")
    for row, equal in pairs():
        yield from (
            (["-ncu"], row+equal, (1, b"", b"sort: disorder <stdin>: "+equal)),
            (["-nCu"], equal+row, (1, b"", b"")),
            (["-n"], row+equal, (0, min(row, equal)+max(row, equal), b"")),
        )


def run(exe, flags, data):
    p = subprocess.run(["sort", *flags], executable=exe, input=data, capture_output=True,
                       env=dict(os.environ, LC_ALL="C"), timeout=5)
    return p.returncode, p.stdout, p.stderr


def check(exe, sbase):
    failed = 0
    count = 0
    for flags, data, expected in cases():
        count += 1
        ref = run(sbase, flags, data)
        if ref != expected:
            raise ValueError(("unexpected sbase result", flags, data, ref, expected))
        actual = run(exe, flags, data)
        if actual != ref:
            print(flags, data, "expected", ref, "got", actual)
            failed += 1
    if count != 85 or failed:
        raise ValueError(("numeric key checks", count, "differences", failed))
    print(exe.name, count, "numeric key cases matched sbase")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("sbase", type=Path)
    args = parser.parse_args()
    check(args.executable.resolve(), args.sbase.resolve())
