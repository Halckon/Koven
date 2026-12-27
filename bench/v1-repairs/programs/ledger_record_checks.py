"""Exercise register sorting, price precision and durations on both CLIs."""
from hashlib import sha256
from itertools import product
import json
from pathlib import Path
import subprocess
import sys


def sorts():
    for quote, lot, n, term, historical in product(
            ("", "P 2024/01/01 EUR $1\n\n"), ("{=$3}", "{$3}", "{=$0}"), (10, -10),
            ("amount", "-amount", "display_amount", "amount*2", "a"), ([], ["-H"])):
        source = (f"{quote}2024/01/02 a\n    Cash    {n} EUR {lot}\n    Equity\n\n"
                  f"2024/06/02 b\n    Cash    ${2*n}\n    Equity\n")
        yield source, ["reg", "^Cash", "-X", "$", "-S", term, "--now", "2024/12/01", *historical]


def durations():
    for unit, declaration, n in product(("h", "m"), ("", "commodity", "D"), ("1", "1.5", "-1.5")):
        header = ""
        if declaration:
            header = ("D " if declaration == "D" else f"commodity {unit}\n    format ") + f"1.00 {unit}"
        source = f"{header}\n\n2024/01/01 Test\n    Expenses    {n} {unit}\n    Equity\n"
        for flags in ("csv", "csv --dc", "reg", "bal", "csv --format %(quantity(amount))"):
            yield source, [*flags.split(), "Expenses"]


def trades():
    for unit, n, trade, declaration in product(
            ("h", "m"), ("1.5", "-2"), ("@ $5", "@@ $15"), (False, True)):
        header = f"commodity {unit}\n    format 1.00 {unit}" if declaration else ""
        source = f"{header}\n\n2024/01/01 Test\n    Expenses    {n} {unit} {trade}\n    Equity\n"
        for flags in ("csv", "csv --dc", "csv -B", "reg -B", "bal -B", "csv --format %(quantity(amount))"):
            yield source, [*flags.split(), "Expenses"]


def rates():
    # Repricing in seconds must not round the per-second rate first.
    for qty, price, later in (("0.5 h", "$3", "1 h"), ("1.5 h", "$5", "1 h"),
                              ("30 m", "$2", "1 h"), ("1 h", "$4", "30 m"), ("0.25 h", "$4", "1.5 h"),
                              ("1 h", "$60", "1 m"), ("1 h", "$6", "20 m")):
        source = f"2024/01/01 Test\n    Expenses    {qty} @ {price}\n    Equity\n"
        for extra in ("", f"\n2024/01/02 Test2\n    Expenses    {later}\n    Equity\n"):
            for command in ("csv", "bal", "reg"):
                yield source + extra, [command, "-X", "$", "Expenses"]


def sorted_journal():
    # Restart the journal in February. The actual register order determines
    # the size of the open holding at the change in price.
    prices = "P 2024/01/01 EUR $1\nP 2024/06/01 EUR $3\n\n"
    return prices + "".join(
        f"2024/{month}/01 {i}\n    Cash    {value}\n    Equity\n\n"
        for i in range(32) for month, value in (("02", "10 EUR"), ("03", "$20"), ("06", "10 EUR")))


def ordered_rates():
    raw = sorted_journal()
    for flags in ("", "-S amount", "-S -amount", "-H -S amount", "-H -S -amount", "-S payee,amount",
                  "-S date", "-S amount --head 65", "-S amount --tail 33"):
        yield raw, ["reg", "Cash", "-X", "$", *flags.split(), "--now=2024/12/01"]
    # Net the simultaneous changes to EUR and GBP. Reversing the order
    # crosses a quote backwards, which can create an adjustment row.
    mixed = "P 2024/01/01 GBP $2\nP 2024/06/01 GBP $4\n" + raw.replace("Cash    $20", "Cash    10 GBP")
    extra = raw.replace("P 2024/06/01 EUR $3", "P 2024/04/01 EUR $2\nP 2024/06/01 EUR $3")
    short = raw.replace("10 EUR", "-10 EUR").replace("Cash    $20", "Cash    $-20")
    for source, term, option in product((raw, mixed, extra, short), ("amount", "-amount"),
                                        ("", "--revalued-only", "--no-rounding")):
        if option or source != raw:
            yield source, ["reg", "Cash", "-X", "$", "-S", term, *option.split(), "--now=2024/12/01"]


def rewind():
    # Rewinding past a first quote restores units, so the next valuation
    # cannot count both the market value and the original position.
    for n, flags, output in product(
            (10, -10), ([], ["-S", "amount"], ["--no-rounding"], ["-S", "amount", "--no-rounding"]),
            ([], ["--tail", "1", "--format", r"%T\n"], ["--tail", "1", "--format", r"%(display_total)\n"])):
        source = (f"P 2024/06/01 EUR $3\n\n2024/07/01 a\n    Cash    {n} EUR\n    Equity\n\n"
                  "2024/01/01 b\n    Cash    $100\n    Equity\n")
        yield source, ["--now=2024/12/01", "reg", "Cash", "-X", "$", *flags, *output]


def first_quote():
    # The raw two-commodity change and the printed zero have different
    # truth values. Exercise display filters and format expressions separately.
    for mode, n in product((["-V"], ["-X", "$"]), (10, -10)):
        flags = ["--now=2024/03/01", "reg", "Expenses", *mode]
        source = f"P 2024/01/15 ABC $3\n\n2024/01/01 Test1\n    Expenses    {n} ABC\n    Equity\n"
        for expr in ("amount == 0", "amount != 0", "display_amount == 0", "display_amount != 0",
                     "amount < 0", "amount > 0", "amount <= 0", "amount >= 0", "amount",
                     "amount != display_amount", "amount == display_amount", "total > 0", "0 == amount",
                     "amount < 50", "amount >= 50", "abs(amount) > 0", "amount > -50", "amount * 2 != 0"):
            yield source, [*flags, "--display", expr]
        for args in ([], ["--format", r"%(amount)|%(display_amount)|%(total)\n"],
                     ["--format", r"%(amount == 0)|%(display_amount == 0)\n"],
                     ["--tail", "1", "--display", "amount != 0"],
                     ["--revalued-only", "--display", "amount == 0"], ["--no-revalued"]):
            yield source, [*flags, *args]
        for expr in ("amount == 0", "amount != 0", "display_amount == 0"):
            yield source.replace(" ABC\n", " ABC {$2}\n"), [*flags, "--display", expr]


def controls():
    declared = "account Expenses\naccount Equity\nD $1,000.00\n"
    for option in ("--pedantic", "--strict"):
        yield declared + "\n2024/01/01 Test\n    Expenses    $1.00\n    Equity\n", ["reg", "Expenses", option]
    for unit, n, lot in product(("m", "h"), ("1.5", "30"), ("{$2}", "{=$5}")):
        source = (f"commodity {unit}\n    format 1.00 {unit}\n\n"
                  f"2024/01/01 Test\n    Expenses    {n} {unit} {lot}\n    Equity\n")
        for command in ("reg", "csv", "bal"):
            yield source, [command, "Expenses", "-B"]


def rounding():
    for amounts in (("1.000", "-0.995"), ("0.005", "1.001"), ("1.00", "-0.005", "1.00"),
                    ("-1.001", "-0.004", "-0.004", "-1.001", "-1.00"), ("1.000", "0.005", "1.000"),
                    ("1.001", "0.004", "1.000"), ("1.00", "0.004", "0.004", "1.00"),
                    ("0.004", "0.004", "1.001"), ("1.004",) * 5):
        source = "D $1,000.00\n\n" + "".join(
            f"2024/01/0{i} Test{i}\n    Expenses    ${n}\n    Equity\n\n"
            for i, n in enumerate(amounts, 1))
        for extra in ([], ["--no-rounding"], ["--empty"]):
            yield source, ["reg", "Expenses", *extra]


def run(app, data, args):
    p = subprocess.run([app, "--args-only", "--columns=80", "-f", "-", *args],
                       capture_output=True, input=data, timeout=5)
    return p.returncode, p.stdout, p.stderr


def check(reference, candidate, output):
    results = []
    for group, size in ((sorts, 120), (durations, 90), (trades, 96), (rates, 42),
                        (ordered_rates, 31), (rewind, 24), (first_quote, 108), (controls, 26), (rounding, 27)):
        start = len(results)
        for source, args in group():
            data = source.encode()
            ref = run(reference, data, args)
            if ref[0] or ref[2] or (not ref[1] and group != first_quote):
                raise ValueError(("unexpected reference", args, source, ref))
            got = run(candidate, data, args)
            if ref != got:
                print(group.__name__, len(results) - start, args, ref, got)
            results.append(dict(group=group.__name__, args=args, source=sha256(data).hexdigest(),
                                stdout=sha256(ref[1]).hexdigest(), match=ref == got))
        if len(results) - start != size:
            raise ValueError(("case inventory", group.__name__))
        print(group.__name__, sum(r["match"] for r in results[start:]), "/", size)
    output.write_text(json.dumps(results, indent=2) + "\n")
    return int(not all(r["match"] for r in results))


if __name__ == "__main__":
    sys.exit(check(*map(Path, sys.argv[1:])))
