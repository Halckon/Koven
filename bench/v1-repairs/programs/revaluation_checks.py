"""Compare Ledger's cleared and register reports against the native original."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys


def cases(journal):
    for price in (155, 140, 160, 150, 170):
        for state in ("first", "second", "both", "none"):
            data = journal.replace("$170", f"${price}")
            if state in ("none", "second"):
                data = data.replace("* Buy", "Buy")
            if state in ("both", "second"):
                data = data.replace("02/01 Buy", "02/01 * Buy")
            for opt in (["-V"], ["-X", "$"]):
                yield "cleared", data, ["cleared", *opt, "--unrealized"]
    for price in (155, 156, 154, 170, 140):
        for opt in (["-V", "--invert"], ["-V", "--cleared"], ["-V", "--no-revalued"],
                    ["-X", "$", "--unrealized-gains", "MyGain", "--unrealized-losses", "MyLoss"]):
            data = journal.replace("$170", f"${price}")
            yield "cleared-options", data, ["cleared", *opt, "--unrealized"]
    for price in ("$150.00", "15.33 EUR", "EUR 15.33", "15 EUR", "€2", "€2.001"):
        target = price.strip(" 0123456789.")
        data = f"""2024/01/01 Opening
    Assets:Brokerage       10 AAPL {{{price}}}
    Equity:Opening        -10 AAPL {{{price}}}
"""
        yield "lot", data, ["bal", "-X", target, "--unrealized", "--now", "2024/03/01"]
    # Two sub-cent changes can sum to a visible cent. Opposite changes
    # can also cancel even when either one alone would be visible.
    for a, b in (("1.50", "3.50"), ("0.50", "3.50"), ("2.50", "1.50"), ("2.50", "2.50"),
                 ("1.004", "3.004"), ("1.006", "3.006")):
        data = f"""P 2024/01/01 AAA $1.00
P 2024/01/01 BBB $3.00
P 2024/02/01 AAA ${a}
P 2024/02/01 BBB ${b}

2024/01/01 Buy
    Assets:Stock    1 AAA @ $1.00
    Assets:Stock    1 BBB @ $3.00
    Assets:Cash    $-4.00
"""
        for opt in (["-X", "$"], ["-V"], ["-X", "$", "--unround"], ["-X", "$", "--no-revalued"]):
            yield "simultaneous", data, ["reg", "Stock", *opt, "--now", "2024/03/01"]
    for first in ("AAA", "BBB"):
        for opt in (["-X", "$"], ["-V"], ["-X", "$", "-S", "date"]):
            for change in ("1.50", "1.00", "0.50"):
                data = f"""P 2024/01/01 {first} $1.00
P 2024/02/01 AAA ${change}
P 2024/02/01 BBB $3.50

2024/01/01 Buy
    Assets:Stock    1 AAA
    Assets:Stock    1 BBB
    Assets:Cash
"""
                yield "first-quote", data, ["reg", "Stock", *opt, "--now", "2024/03/01"]
    # The visibility threshold applies to the combined change. Running
    # totals use the repriced holdings, not the sum of printed changes.
    modes = (["-X", "$"], ["-V"], ["-X", "$", "-S", "date"], ["-X", "$", "--unround"])
    for label, quotes in (
        ("half", [("1.002", "3.003")]),
        ("half", [("0.998", "2.997")]),
        ("carry", [("1.003", "3.003"), ("1.006", "3.006")]),
        ("carry", [("0.997", "2.997"), ("0.994", "2.994")]),
        ("hidden", [("1.002", "3.002"), ("1.005", "3.005")]),
        ("hidden", [("0.998", "2.998"), ("0.995", "2.995")]),
        ("hidden-half", [("1.002", "3.003"), ("1.005", "3.006")]),
        ("hidden-half", [("0.998", "2.997"), ("0.995", "2.994")]),
    ):
        data = "P 2024/01/01 AAA $1.00\nP 2024/01/01 BBB $3.00\n"
        for day, (a, b) in zip(("01", "20"), quotes):
            data += f"P 2024/02/{day} AAA ${a}\nP 2024/02/{day} BBB ${b}\n"
        data += """
2024/01/01 Buy
    Assets:Stock    1 AAA @ $1.00
    Assets:Stock    1 BBB @ $3.00
    Assets:Cash    $-4.00
"""
        for opt in modes:
            yield label, data, ["reg", "Stock", *opt, "--now", "2024/03/01"]
    for change in ("1.005", "0.995", "1.006", "0.994"):
        data = f"""P 2024/01/01 AAA $1.00
P 2024/02/01 AAA ${change}
P 2024/02/01 BBB $3.50

2024/01/01 Buy
    Assets:Stock    1 AAA
    Assets:Stock    1 BBB
    Assets:Cash
"""
        for opt in modes:
            yield "first-half", data, ["reg", "Stock", *opt, "--now", "2024/03/01"]


def dates(journal):
    # With two valuation expressions, only the converted balance supplies
    # intermediate pricing dates. Cash can cancel it until the next posting.
    residual = journal.rstrip().replace("$-1,500.00", "$-1,499.00") + "\n    Equity:Start   $-1.00\n"
    later = journal + """
2024/01/25 Cash
    Assets:Cash    $20.00
    Equity:Other
"""
    for label, data, account in (("flat", journal, []), ("stock", journal, ["Stock"]),
                                 ("residual", residual, ["Assets"]), ("next", later, [])):
        for mode in (["-V"], ["-X", "$"], ["--market", "-X", "$"], ["-X", "$", "-V"],
                     ["-V", "-X", "$", "-S", "date"], ["-V", "-X", "$", "--unround"],
                     ["-V", "-X", "$", "--display", "amount"]):
            for end in (["--now=2024/02/01"], ["--now=2024/03/01"], ["--end", "2024/03/02"]):
                yield label, data, ["reg", *account, *mode, *end]
    for value in ("0.001", "0.005", "0.006", "1.00"):
        data = f"""commodity $
    format $1,000.00

2024/01/01 Buy
    Assets:Stock    ${value}
    Assets:Cash    $-{value}
"""
        for opts in ([], ["--empty"], ["Stock"]):
            yield "tiny", data, ["reg", "-V", *opts, "--now=2024/03/01"]


def sales():
    # Rounding the sale before removing the holding can leave an extra
    # cent in the balance. A sorted adjustment must print the payee once.
    for a, b in (("1.002", "3.003"), ("0.998", "2.997"), ("1.003", "3.003"), ("0.997", "2.997")):
        x, y = ("1.006", "3.006") if a.startswith("1.") else ("0.994", "2.994")
        for name in ("AAA", "BBB"):
            for group, extra in (("sale", ""), ("later-sale", f"P 2024/02/20 AAA ${x}\nP 2024/02/20 BBB ${y}\n")):
                data = f"""P 2024/01/01 AAA $1.00
P 2024/01/01 BBB $3.00
P 2024/02/01 AAA ${a}
P 2024/02/01 BBB ${b}
{extra}
2024/01/01 Buy
    Assets:Stock    1 AAA @ $1.00
    Assets:Stock    1 BBB @ $3.00
    Assets:Cash    $-4.00

2024/02/22 Later
    Assets:Stock    -1 {name}
    Assets:Cash
"""
                for mode in (["-X", "$"], ["-V"], ["-X", "$", "-S", "date"], ["-X", "$", "--unround"]):
                    yield group, data, ["reg", "Stock", *mode, "--now", "2024/03/01"]


def gains(regress):
    # First quotes retire several original currencies together. The
    # historical cost retains its precision, including a fractional cent.
    journal = (regress / "536.test").read_text().split("\ntest ", 1)[0] + "\n"
    for args in ("One", "Two", "Institution", "Assets", "", "--head 1 Assets", "--tail 1 Assets",
                 "--now 2018/02/10 Assets", "--revalued-only Assets", "--no-revalued Assets",
                 "--empty One or Two or Institution"):
        yield "gain", journal, ["reg", "--exchange", "CAD", "--gain", *args.split()]
    # A second purchase can change the rate for the first holding.
    for units, day in (("3", "03"), ("-3", "03"), ("3", "01")):
        data = f"""P 2022/04/03 ABC 3.50 USD
P 2022/04/{day} USD 0.75 EUR
P 2022/04/04 USD 0.80 EUR

2022/04/01 Buy
    Assets:Stock  {units} ABC @ 2.00 USD
    Bank

2022/04/02 Buy
    Assets:Stock  4 ABC @ 2.25 USD
    Bank
"""
        yield "gain-cross", data, ["reg", "-X", "EUR", "-G", "Stock"]
        if (units, day) == ("3", "03"):
            for before, after in (("2.00 USD", "2.0001 USD"), ("2.25 USD", "2.25 EUR")):
                yield "gain-cost", data.replace(before, after), ["reg", "-X", "EUR", "-G", "Stock"]
            # For the same pair and timestamp, journal order determines
            # whether the trade replaces the quote or vice versa.
            same = data.replace("04/03 ABC", "04/02 ABC")
            for quotes in (same, same.replace("04/03 USD", "04/02 USD")):
                rates, trades = quotes.split("\n\n", 1)
                for body in (quotes, trades + "\n" + rates + "\n"):
                    yield "gain-same-day", body, ["reg", "-X", "EUR", "-G", "Stock"]
    # Advance even a half-cent change without taking a transaction slot.
    # At the next price, the displayed delta and total can differ by a cent.
    for units, first, last in ((3, "2.001", "3.00"), (3, "2.001", "2.005"), (3, "1.999", "1.995"),
                               (1, "2.005", "2.016"), (1, "1.995", "1.984")):
        data = f"""commodity $
    format $1.00

2022/04/01 Buy
    Assets:Stock  {units} ABC @ $2.00
    Bank

P 2022/04/02 ABC ${first}
P 2022/04/04 ABC ${last}
"""
        for flags in ([], ["--head", "1"], ["--tail", "2"], ["--empty"], ["--unround"]):
            yield "gain-tiny", data, ["reg", "Stock", "-X", "$", "-G", *flags]
        if units == 1:
            # One visible source balance is enough for a first quote.
            price = "0.005" if first == "2.005" else "0.006"
            switch = data.replace("@ $2.00", "@ 1.00 EUR").replace("$" + first, "$" + price)
            yield "gain-switch", switch, ["reg", "Stock", "-X", "$", "-G"]


def check(source, reference, candidate, output):
    regress = source / "test/regress"
    cleared = (regress / "unrealized-footing-two-lots.test").read_text().split("test bal")[0]
    prices = (regress / "cov9-history-map-prices.test").read_text().split("test reg")[0]
    rows = []
    for group, data, args in (*cases(cleared), *dates(prices), *sales(), *gains(regress)):
        digests = []
        for app in (reference, candidate):
            p = subprocess.run([app, "--args-only", "--columns=80", "-f", "-", *args],
                               input=data.encode(), capture_output=True, timeout=5)
            if p.returncode or p.stderr or (not p.stdout and group != "tiny"):
                raise ValueError((app, group, args, p.returncode, p.stderr))
            digests.append(sha256(p.stdout).hexdigest())
        rows.append(dict(group=group, args=args, source=sha256(data.encode()).hexdigest(),
                         stdout=digests, match=digests[0] == digests[1]))
    if len(rows) != 363 or len({(row["source"], tuple(row["args"])) for row in rows}) != len(rows):
        raise ValueError("incomplete or duplicate revaluation inventory")
    output.write_text(json.dumps(rows, indent=2) + "\n")
    print("revaluation", sum(row["match"] for row in rows), "/", len(rows))
    return int(not all(row["match"] for row in rows))


if __name__ == "__main__":
    sys.exit(check(*map(Path, sys.argv[1:])))
