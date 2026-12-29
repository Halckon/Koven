"""Exercise forced units and C exchange edges without rounding individual rows."""
from itertools import product


def cases():
    yield from chained()
    yield from repricing()
    now = "--now=2024/06/01"
    for i, amount in enumerate(("1s", "30s", "-90s", "1.125h", "0.75 m", "2.0h",
                                "50 s", "5400s", "90m", "1800s", "180s")):
        raw = f"2024/01/01 Time\n    A    {amount}\n    B\n".encode()
        for cmd, unit in product(("reg", "bal"), ("s", "m", "h")):
            yield f"time-{i}-{cmd}-{unit}", raw, [now, cmd, "-X", unit]

    # Once reduced, a posting is already in the smaller unit. A later
    # market quote must not retroactively change the quantity.
    for i, (decl, src, dst) in enumerate((("1.00 EUR = $1.30", "EUR", "$"),
                                          ("2 EUR = $3.00", "EUR", "$"),
                                          ("2 EA = 5.00 USD", "EA", "USD"),
                                          ("1.00 EUR = 1.20 GBP", "EUR", "GBP"))):
        for sym, target in ((src, dst), (dst, src)):
            for j, price in enumerate(("", f"P 2024/02/01 {src} 2.50 {dst}\n")):
                data = f"C {decl}\n{price}\n2024/01/01 Trade\n    A    10 {sym}\n    B\n".encode()
                for cmd in ("reg", "bal"):
                    yield f"conversion-{i}-{j}-{sym}-{cmd}", data, [now, cmd, "-X", target]

    for i, amount in enumerate(("1s", "2s", "3s", "4s", "15s", "75s", "90s", "-90s",
                                "100s", "5400s", "1m", "90m", "1.555h")):
        raw = f"2024/01/01 Time\n    A    {amount}\n    B\n\n".encode()*2
        for cmd, unit in product(("bal", "reg"), ("h", "m", "s")):
            yield f"cumulative-{i}-{cmd}-{unit}", raw, [now, cmd, "-X", unit, "A"]

    for n in ("3.015", "30000000", "0.015", "30.045", "-3.015"):
        raw = f"C 3 EUR = 1.00 USD\n\n2024/01/01 Rate\n    A    {n} EUR\n    B\n".encode()
        for cmd in ("bal", "reg"):
            yield f"cost-{n}-{cmd}", raw, [now, cmd, "-X", "USD", "A"]

    for i, (decl, amount, target) in enumerate(ratios()):
        tx = f"2024/01/01 Example\n    A    {amount}\n    B\n\n"
        raw = (decl+"\n"+tx*(1 if decl else 2)).encode()
        for cmd in ("bal", "reg"):
            yield f"ratio-{i}-{cmd}", raw, [now, cmd, "-X", target, "A"]


def ratios():
    for n in ("0.67", "-0.67", "1.33", "12.03", "10.01", "20.25"):
        yield "C 3.00 EUR = 2.00 USD", n+" USD", "EUR"
    for n in ("1.000123", "-1.000123", "10.012345", "2.000009"):
        yield "C 0.000001 EUR = 0.000001 USD", n+" EUR", "USD"
    for n in ("0.025m", "-0.025m", "0.015m", "0.075m", "1.5s"):
        yield "", n, "s"
    # The unit rate exceeds the nine-digit fixed scale or rounds to zero.
    # The actual conversion of the requested amount is still representable.
    for left, right in (("100000000", "0.01"), ("0.000000001", "10"),
                        ("3000000000", "1.00"), ("0.000000003", "60.00")):
        decl = f"C {left} EUR = {right} USD"
        for value, src, dst in ((left, "EUR", "USD"), (right, "USD", "EUR")):
            for sign in ("", "-"):
                yield decl, f"{sign}{value} {src}", dst


def chained():
    # Intermediate fractions must survive a second conversion or a return
    # to the original currency. Also cover a genuine later market price.
    small = "C 100000000 EUR = 0.01 USD"
    pair = small+"\nC 0.01 USD = 100000000 GBP"
    for i, (declaration, amount, target) in enumerate((
        (small, "6 EUR", "EUR"), (small, "1 EUR", "EUR"),
        (pair, "6 EUR", "GBP"), (pair, "6 GBP", "EUR"),
        (pair, "1 GBP", "EUR"), (pair, "1 EUR", "EUR"),
        ("C 100000000 m = 0.01 USD", "100000000 m", "USD"),
        ("C 0.000000001 h = 10 USD", "0.000000001 h", "USD"),
        ("C 1.00 EUR = 1.30 USD\nP 2024/02/01 EUR 2.50 USD", "10 EUR", "EUR"),
    )):
        for cmd, sign in product(("reg", "bal"), ("", "-")):
            data = f"{declaration}\n\n2024/01/01 X\n    A    {sign}{amount}\n    B\n"
            yield f"chain-{i}-{cmd}-{sign}", data.encode(), ["--now=2024/06/01", cmd, "-X", target, "A"]


def repricing():
    # A non-integral reduction cannot be allowed to select a later P
    # quote for the original currency. Include the reverse destination.
    for i, (declaration, amount, target) in enumerate((
        ("C 3 EUR = 1.00 USD\nP 2024/02/01 EUR 2.50 USD", "1 EUR", "USD"),
        ("C 2 EUR = 1.00 USD\nP 2024/02/01 EUR 2.50 USD", "1.000000001 EUR", "USD"),
        ("C 3 EUR = 1.00 USD\nP 2024/02/01 EUR 2.50 USD", "1 EUR", "EUR"),
        ("P 2023/01/01 EUR 10.000000001 USD\nP 2023/01/01 USD 10.000000001 GBP", "1 EUR", "GBP"),
        ("P 2023/01/01 USD 1000.000000001 GBP", "1 EUR @ 10.000001 USD", "GBP"),
    )):
        data = f"{declaration}\n\n2024/01/01 X\n    A    {amount}\n    B\n"
        for cmd in ("bal", "reg"):
            yield f"reprice-{i}-{cmd}", data.encode(), ["--now=2024/06/01", cmd, "-X", target, "A"]
