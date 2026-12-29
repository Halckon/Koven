"""Compare lot identities before stripping calculated fields and formatting totals."""
import json
from pathlib import Path
import sys
from ledger_lot_checks import digest, evidence, journal, run


def cases():
    for a, b in (("@ $1.123456781", "@ $1.123456782"), ("@ $1.1234567891", "@ $1.1234567892"),
                 ("@ $1.1234567849", "@ $1.1234567850"), ("@ $1.9999999999", "@ $2"),
                 ("@ $1.123456781", "{$1.12345678} [2024/01/01]"),
                 ("{$1.12345678} [2024/01/01]", "@ $1.123456781"),
                 ("@ =$1.1234567891", "@ =$1.1234567892"), ("{ = $1 }", "{{ = $2 }}")):
        data = b"D $1.00\n\n" + journal((1, "One", "1 ABC "+a), (1, "One", "2 ABC "+b))
        for flag in ("--lots", "--lots-actual", "--lots-fifo", "--lots-lifo"):
            yield data, ["bal", "Assets", flag]
    for a, b in [("1 ABC @ $1.123456781", "$2.00"), ("$2.00", "1 ABC @ $1.123456781")]:
        yield journal((1, "One", a), (2, "One", b)), ["bal", "--lots", "Assets"]
    # Keep cash separate from the display-rounded unit price. A midpoint
    # crossed only by the tenth digit still affects the register adjustment.
    for rates in (("1.12345",), ("1.0049999999",), ("1.0050000001",), ("1.005",),
                  ("1.0049999999", "1.0049999999"), ("1.0050000001", "1.0050000001")):
        posts = [(i+1, "One", "1 ABC @ $"+rate) for i, rate in enumerate(rates)]
        data = b"D $1.00\n\n" + journal(*posts)
        for args in (["bal", "--lots"], ["reg", "--lots-actual"], ["reg", "--lots-fifo", "--format", "%t/%T\\n"]):
            yield data, [*args, "Equity"]
    for cost in ("{ = $1 } @ = $1", "{{ = $1 }} @ = $1", "[2020/01/01] @ $1.1234567892", "(@) = $1.1234567892"):
        data = b"D $1.00\n\n" + journal((1, "One", "1 ABC "+cost))
        for flag in ("--lots-fifo", "--lots-actual"):
            yield data, ["bal", "Assets", flag]
    data = journal((1, "One", "1 ABC @ $5"), (2, "One", "2 ABC @ $7"))
    for flag in ("--lots", "--lots-actual"):
        for field in ("scrub(total_expr)", "justify(scrub(total_expr), 41, 31, true)",
                      "justify(scrub(total_expr), 25, 16, false)", "justify(scrub(total_expr), 32, 0, true)"):
            yield data, ["reg", "Assets", flag, "--format", "%("+field+")\\n"]


def main(candidate, reference, output):
    env = {"LC_ALL": "C", "TZ": "America/Chicago", "PATH": "/usr/bin:/bin"}
    rows = []
    for data, args in cases():
        command = ["--args-only", "--columns=80", "-f", "-", *args]
        expected = run(reference, command, data, env)
        actual = run(candidate, command, data, env)
        if expected[0] or not expected[1] or expected[2]:
            raise ValueError((data, args, expected))
        if actual != expected:
            print(len(rows), data, args, expected, actual)
        rows.append(dict(input=digest(data), args=args, reference=evidence(expected),
                         candidate=evidence(actual), match=actual == expected))
    with output.open("x") as out:
        json.dump(rows, out, indent=2)
        out.write("\n")
    print("lot precision", sum(r["match"] for r in rows), "/", len(rows))
    return int(len(rows) != 68 or not all(r["match"] for r in rows))


if __name__ == "__main__":
    sys.exit(main(*(Path(s).resolve() for s in sys.argv[1:])))
