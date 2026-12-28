"""Focused valuation controls. Each row runs on stdin against stock Ledger."""
def cases():
    opening = """2024/01/01 Deposit
    Assets:Trade    20.00 EUR
    Equity

"""
    reversal = """2024/01/02 Reverse
    Assets:Trade    -20.00 EUR
    Equity

"""
    def trade(price, quantity=1, offset="Assets:Trade"):
        return f"""2024/01/03 Trade
    Assets:Trade    {quantity} FUND @ {price} EUR
    {offset}

P 2024/02/01 FUND 1.5 EUR
"""
    for key, data, flags in (
        ("round-up", opening + trade("1.33888"), "-X EUR,USD"),
        ("negative", opening + trade("1.33333", -1), "-V"),
        ("single", opening + trade("1.33333"), "-X EUR"),
        ("silent", opening + trade("1.33333"), "-X EUR,USD --no-rounding"),
        ("no-opening", opening.replace("20.00", "0.00") + trade("1.33333"), "-X EUR"),
        ("cancel", opening + reversal + trade("1.33333"), "-X EUR,USD"),
        ("cancel-half", opening + reversal + trade("0.005"), "-X EUR,USD"),
        ("converted-only", opening.replace("Assets:Trade", "Other") + trade("1.33333", offset="Cash"), "-V"),
        ("half", opening + trade("0.005"), "-X EUR,USD"),
        ("half-empty", opening + trade("0.005"), "-X EUR --empty"),
        ("half-negative", opening + trade("0.005", -1), "-V"),
        ("below-half", opening + trade("0.00499"), "-X EUR"),
        ("above-half", opening + trade("0.00501"), "-X EUR,USD"),
        ("no-cash-half", opening.replace("20.00", "0.00") + trade("0.005"), "-V"),
    ):
        yield "precision-" + key, data.encode(), ["reg", "--unround", *flags.split(), "Assets"]
    for key, price, amount in (("integer", "6", "1"), ("quoted", "6.50", "1"), ("currency", "6", "1.00")):
        data = f"""2024/01/01 Transfer
    Assets:Vault    2 FUND {{$2.0000}}
    Equity

2024/01/02 Purchase
    Assets:Trade    2 ABC @ $5
    Assets:Cash

P 2024/02/01 ABC ${price}

2024/03/01 Deposit
    Assets:Cash    ${amount}
    Income
"""
        yield "precision-transfer-" + key, data.encode(), ["bal", "-V", "--unrealized", "--now", "2024/04/01"]

    # The zero change on the first quote switches currency without rounding the holding.
    for mode in ("-V", "-X $"):
        for qty in ("0.5", "-0.5"):
            data = f"""2024/01/01 Buy
    Bank  {qty} AAA
    Cash

P 2024/01/03 AAA $1.11
"""
            yield f"precision-switch-{mode[:2]}-{qty}", data.encode(), ["reg", *mode.split(), "--unround", "Bank"]

    # A sub-cent revaluation stays in the raw balance even when no row is emitted.
    for mode in ("-V", "-X $"):
        for qty in ("0.25", "-0.25", "0.5", "-0.5", "0.51", "-0.51", "1.25"):
            base = f"""2024/01/01 Buy
    Bank  {qty} AAA
    Cash

P 2024/01/03 AAA $1.10
P 2024/01/05 AAA $1.11
"""
            for name, tail, extra in (("end", "", []), ("empty", "", ["--empty"]),
                                      ("price", "P 2024/01/06 AAA $1.15\n", []),
                                      ("cash", "\n2024/01/06 More\n    Bank  $1.00\n    Cash\n", [])):
                yield (f"precision-tiny-{mode[:2]}-{qty}-{name}", (base + tail).encode(),
                       ["reg", *mode.split(), "--unround", "Bank", *extra])

    # A quote changes the display currency without creating a cash holding.
    for mode in ("-V", "-X $"):
        for key, date in (("priced", "2023/12/31"), ("switch", "2024/01/02")):
            for qty, more in (("0.25", "1"), ("-0.25", "-1"), ("0.25", "0.25"),
                              ("0.26", "0.26"), ("0.26", "1"), ("0.25", "-0.25")):
                quote = f"P {date} AAA $1.10\n\n"
                first = f"2024/01/01 Buy\n    Bank  {qty} AAA\n    Cash\n\n"
                again = f"2024/01/03 Again\n    Bank  {more} AAA\n    Cash\n"
                data = (quote + first if key == "priced" else first + quote) + again
                yield (f"precision-repeat-{mode[:2]}-{key}-{qty}-{more}", data.encode(),
                       ["reg", *mode.split(), "--unround", "Bank"])
