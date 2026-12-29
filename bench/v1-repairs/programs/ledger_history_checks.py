"""Replay Ledger stock registers with intermediate and direct exchange prices."""
from hashlib import sha256
import json
from pathlib import Path
import shlex
import subprocess
import sys


def history(source):
    data = (source / "test/baseline/opt-historical.test").read_bytes()
    for block in data.split(b"\ntest ")[1:]:
        command, expected = block.split(b"\n", 1)
        yield "opt-historical", data, shlex.split(command.decode()), expected.split(b"end test")[0]

    # The first AAA/USD quote is hidden from the EUR balance. The next
    # USD/EUR quote, if present, must absorb that change on its own date.
    for cost, later in (("", ""), (" @ USD10", " @ USD20"),
                        (" {USD2} @ USD10", " {USD3} @ USD20")):
        for middle in ("", "P 2024/01/04 USD 3 EUR", "P 2024/01/04 AAA 30 USD"):
            data = f"""P 2024/01/01 USD 2 EUR
P 2024/01/01 AAA 10 USD

2024/01/02 Buy
    Assets:Stock    2 AAA{cost}
    Equity

P 2024/01/03 AAA 20 USD
{middle}

2024/01/05 Buy
    Assets:Stock    1 AAA{later}
    Equity
""".encode()
            for opts in (["-X", "EUR"], ["-X", "USD"], ["-X", "EUR", "--no-rounding"],
                         ["-X", "EUR", "-S", "date"], ["-X", "EUR", "--revalued-only"]):
                yield "bridge", data, ["reg", "Stock", *opts, "--now=2024/01/10"], None
            yield "terminal", data.split(b"2024/01/05 Buy")[0], ["reg", "Stock", "-X", "EUR", "--now=2024/01/10"], None


    # The visible adjustment is rounded(total) minus rounded(posting)
    # minus the previous display. Rounding a change first can print two rows.
    for price in ("10.0025", "10.0026", "10.004", "10.005", "10.006", "10.008", "9.996", "9.995"):
        data = f"""D EUR 1,000.00
P 2024/01/01 USD 1 EUR
P 2024/01/01 AAA 10 USD

2024/01/02 Buy
    Assets:Stock    2 AAA
    Equity

P 2024/01/03 AAA {price} USD

2024/01/05 Buy
    Assets:Stock    1 AAA
    Equity
""".encode()
        yield "fraction", data, ["reg", "Stock", "-X", "EUR", "--now=2024/01/10"], None
    for unit in ("1 EUR", "3 USD", "1 XYZ"):
        data = f"""P 2024/01/01 USD 2 EUR
P 2024/01/01 AAA 10 USD

2024/01/02 Buy
    Assets:Stock    2 AAA
    Equity

P 2024/01/03 AAA 20 USD

2024/01/05 Buy
    Assets:Stock    {unit}
    Equity
""".encode()
        yield "next", data, ["reg", "Stock", "-X", "EUR", "--now=2024/01/10"], None


def journal(a="1.004", b="2.001", unit="$"):
    def price(n):
        return f"{n} USD" if unit == "USD" else f"${n}"

    return f"""P 2024/02/01 AAA {price(a)}
P 2024/02/01 BBB {price(b)}

2024/01/01 Buy
    Assets:Stock    1 AAA {{{price("1.00")}}}
    Assets:Stock    1 BBB {{{price("2.00")}}}
    Assets:Cash
"""


def lots():
    # The first decimal P quote can establish precision even if a lot was
    # transferred earlier. A later quote with more digits does not widen it.
    for unit in ("$", "USD"):
        src = journal(unit=unit)
        quotes, posts = src.split("\n\n")
        paid = "1.00 USD" if unit == "USD" else "$1.00"
        cash = f"2024/01/02 Other\n    Cash    {paid}\n    Equity\n"
        for group, data in (
            ("below", src),
            ("tie", journal("1.005", unit=unit)),
            ("above", journal("1.006", unit=unit)),
            ("fixed", src.replace(" {", " {=")),
            ("mixed", journal("1.0", "2.001", unit)),
            ("integer-first", journal("1", "2.001", unit)),
            ("later-price", posts + "\n" + quotes + "\n"),
            ("later-cash", src + "\n" + cash),
            ("earlier-cash", cash + "\n" + src),
            ("declared", f"commodity {unit}\n    format {paid}\n\n" + src),
            ("unpriced", posts),
            ("single", "".join(line for line in src.splitlines(True) if "1 BBB" not in line)),
        ):
            for mode in (["-V"], ["-X", unit]):
                yield group, data, [*mode, "--round"]
    # Ordinary transfers and their pending lots retain their existing display.
    unpriced = journal().split("\n\n")[1]
    for mode in (["-V"], ["-X", "$"]):
        for flags in ([], ["--unround"]):
            yield "unpriced-control", unpriced, [*mode, *flags]
            yield "declared-control", "commodity $\n    format $1.00\n\n" + journal().replace("02/01", "01/01"), [*mode, *flags]


def mixed():
    for other in ("", "    Assets:Stock    1 EUR\n", "    Assets:Stock    -1 EUR\n"):
        for price in ("0.001", "0.005", "0.006", "-0.005", "-0.006", "1.010"):
            j = f"""P 2024/01/01 AAA $1.00
P 2024/02/01 AAA ${price}

2024/01/01 Buy
    Assets:Stock    1 AAA
{other}    Equity
"""
            for flags in ([], ["-S", "date"], ["--empty"], ["--format", "%t/%T\\n"]):
                yield "quote", j, ["reg", "Stock", "-X", "$,EUR", "--now", "2024/03/01", *flags]
    for n in ("0.001", "0.005", "0.006", "1.00"):
        for other in ("", "    Assets:Stock    1 EUR\n"):
            j = f"""commodity $
    format $1,000.00

2024/01/01 Open
{other}    Assets:Stock    ${n}
    Equity
"""
            for mode in ([], ["--empty"], ["-S", "date"], ["--round"]):
                yield "cash", j, ["reg", "Stock", "-X", "$,EUR", "--now", "2024/03/01", *mode]


def cases(source):
    yield from history(source)
    for group, data, mode in lots():
        yield group, data.encode(), ["reg", "Stock", *mode, "--now", "2024/03/01"], None
    for group, data, args in mixed():
        yield group, data.encode(), args, None


def check(source, reference, candidate, output):
    rows = []
    for group, data, args, expected in cases(source):
        a, b = [subprocess.run([exe, "--args-only", "--columns=80", "-f", "-", *args],
                               input=data, capture_output=True, timeout=5) for exe in (reference, candidate)]
        if a.returncode or a.stderr or (not a.stdout and group != "cash") or (expected is not None and a.stdout != expected):
            raise ValueError((group, args, a.returncode, a.stderr, a.stdout))
        match = not b.returncode and not b.stderr and b.stdout == a.stdout
        if not match:
            print(group, args, sha256(data).hexdigest()[:8])
        rows.append(dict(group=group, args=args, source=sha256(data).hexdigest(),
                         stdout=[sha256(r.stdout).hexdigest() for r in (a, b)], match=match))
    keys = {(r["source"], tuple(r["args"])) for r in rows}
    if len(rows) != 249 or len(keys) != len(rows) or sum(r["group"] == "opt-historical" for r in rows) != 24:
        raise ValueError(("incomplete or duplicate history inventory", len(rows)))
    output.write_text(json.dumps(rows, indent=2) + "\n")
    print("history, lots and mixed balances", sum(row["match"] for row in rows), "/", len(rows))
    return int(not all(row["match"] for row in rows))


if __name__ == "__main__":
    sys.exit(check(*map(Path, sys.argv[1:])))
