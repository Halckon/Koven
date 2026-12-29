"""Compare numeric anonymous reports and guard fields that need salted identifiers."""
from hashlib import sha256
from pathlib import Path
import json
import shlex
import sys
import subprocess
import tempfile

from exchange_checks import invoke


BOOK = b"""2024/01/01 (PrivateCode) PrivatePayee ; PrivateNote
    Private:Broker       10 PRIVATE {=$150}
    Private:Checking

2024/01/02 More
    (Private:Bonus)      33.12 HIDDEN
    (Private:Memo)       -$23.50
    (Private:Rewards)    2 PRIVATE
"""

TOTAL = ["--balance-format", r"%/%(scrub(display_total))\n"]


def reports(source):
    for name, numbers in (("unrealized-anonymized", (21, 25)), ("617", (25,)),
                          ("anon-keeps-metadata-salts-hashes", (39,))):
        data = (source / f"test/regress/{name}.test").read_bytes()
        for n in numbers:
            lines = data.splitlines()[:n]
            if lines[-1] != b"end test":
                raise ValueError((name, n))
            command = next(line[5:] for line in reversed(lines) if line.startswith(b"test "))
            yield shlex.split(command.decode()), data
    # Cancel the lot while keeping three non-zero components. Repeated
    # appearances, prefix/suffix styles and the order of first use matter.
    for data in (BOOK, BOOK.replace(b"33.12 HIDDEN", b"HIDDEN33.12"),
                 BOOK.replace(b"33.12 HIDDEN", b"HIDDEN -33.12"),
                 BOOK.replace(b"PRIVATE", b"OTHER").replace(b"2 OTHER", b"2 HIDDEN")):
        for flags in ([], ["-V"], ["-V", "--unrealized"], ["-X", "$", "--unrealized"]):
            yield ["bal", "--anon", *flags, *TOTAL], data


def guards():
    for flags in ([], ["--format", "%a"], ["--format", "%/%(account)"],
                  ["--format", "%/%(scrub(display_total))%/%A"], ["--append-format", "%a", *TOTAL],
                  ["--group-by", "payee", *TOTAL], ["--strict", *TOTAL], ["--price-db", "Private", *TOTAL]):
        yield ["bal", "--anon", *flags], BOOK
    for command in ("print", "reg", "accounts", "payees"):
        yield [command, "--anon"], BOOK
    for data in (b"--format %a\n", b"include Private\n", b"2024/01/01 Private\n    Private  HIDDEN\n",
                 BOOK.replace(b"\n\n2024/01/02 More", b"")):
        yield ["bal", "--anon", *TOTAL], data


SORT = ["bal", "--anon", "--flat", "--sort", "T", "--balance-format",
        r"%(scrub(display_total))\n%/%(scrub(display_total))\n"]


def sort_checks(reference, candidate):
    exact = []
    for a, b in ((10, 2), (2, 10), (-10, 2), (-2, -10), (-10, -2), (2, 2)):
        data = f"2020-01-01 Trade\n    (A)  {a} EUR\n    (B)  {b} USD\n".encode()
        first, second = (invoke(exe, SORT, data) for exe in (reference, candidate))
        if first[0] or first[2] or not first[1] or first != second:
            raise ValueError(("anonymous currency sort", a, b, first, second))
        exact.append(dict(amounts=[a, b], stdout=sha256(second[1]).hexdigest()))

    # A positive A and negative B can change row order across salted
    # reference runs. Only those two rows are unordered. The total is fixed.
    header = b"2020-01-01 Trade\n"
    debit, credit = b"    (A)  10 EUR\n", b"    (B)  -2 USD\n"
    total = b"10 A\n-2 B\n"
    data = header + debit + credit
    rc, out, err = invoke(reference, SORT, data)
    lines = out.splitlines(keepends=True)
    if rc or err or sorted(lines[:2]) != sorted(total.splitlines(keepends=True)) or b"".join(lines[2:]) != total:
        raise ValueError(("anonymous mixed-sign reference", rc, out, err))

    # The candidate must consistently use label order, even when a hidden
    # zero previously caused a cycle (positive A < negative B < zero < A).
    zero, offset = b"    (Z)  1 EUR\n", b"    (Z)  -1 EUR\n"
    variants = {
        "mixed": data,
        "zero-first": header + zero + debit + credit + offset,
        "zero-middle": header + debit + zero + credit + offset,
        "zero-last": header + debit + credit + zero + offset,
        "zero-reversed": header + zero + credit + debit + offset,
        "literal-zero": header + debit + b"    (Z)  0 EUR\n" + credit,
    }
    repeats = 3
    for name, journal in variants.items():
        for _ in range(repeats):
            result = invoke(candidate, SORT, journal)
            if result != (0, total + total, b""):
                raise ValueError(("anonymous stable sort", name, result))
    return dict(exact=exact, unordered_reference=dict(rows=["10 A", "-2 B"], total=["10 A", "-2 B"]),
                stable_candidate=dict(cases=list(variants), repeats=repeats, stdout=sha256(total + total).hexdigest()))


def check(source, reference, candidate, output=None):
    cases = list(reports(source))
    for args, data in cases:
        a, b = (invoke(exe, args, data) for exe in (reference, candidate))
        if a[0] or a[2] or not a[1] or a != b:
            raise ValueError(("anonymous report", args, a, b))
    rejected = list(guards())
    for args, data in rejected:
        rc, out, err = invoke(candidate, args, data)
        if rc != 64 or out or not err.startswith(b"unsupported: ") or any(
            word in err.lower() for word in (b"private", b"hidden")
        ):
            raise ValueError(("anonymous disclosure guard", args, rc, out, err))
    # Parser diagnostics usually include the source file name. In anonymous
    # reports even malformed transactions must not identify the journal owner.
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "Private.dat"
        path.write_bytes(b"2024/01/01 Private\n    Private  4 HIDDEN\n    Private:A\n    Private:B\n")
        proc = subprocess.run([candidate, "--args-only", "-f", path, "bal", "--anon", *TOTAL],
                              capture_output=True, timeout=10)
        if proc.returncode != 64 or proc.stdout or proc.stderr != b"unsupported: anonymous journal\n":
            raise ValueError("anonymous file diagnostic")
    sorting = sort_checks(reference, candidate)
    if output is not None:
        summary = dict(reports=len(cases), rejections=len(rejected) + 1, sorting=sorting)
        output.write_text(json.dumps(summary, sort_keys=True, indent=2) + "\n", encoding="utf-8")
    print("anonymous numeric reports", len(cases), "rejections", len(rejected) + 1)
    print("anonymous sorting exact", len(sorting["exact"]), "unordered reference", 1,
          "stable candidate", len(sorting["stable_candidate"]["cases"]))


if __name__ == "__main__":
    check(*map(Path, sys.argv[1:]))
