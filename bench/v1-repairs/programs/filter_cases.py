"""Display comparisons on monthly account subtotals before and after collapse."""


def journal(a, b, *, same=False):
    return f"""2024/01/01 One
    Expenses:A   {a} USD
    Equity
2024/01/02 Two
    Expenses:{'A' if same else 'B'}   {b} EUR
    Equity
""".encode()


def cases():
    # Multiple matching accounts, one of which holds both currencies.
    next_month = b"""2024/02/01 Next
    Expenses:B   5 USD
    Equity
"""
    mixed = journal(1, 2) + b"""2024/01/03 Third
    Expenses:A   4 EUR
    Equity
""" + next_month
    for mode in ("show expr", "--display"):
        for key, data, expr, flags in (
            ("two", mixed, "amount>0", ""),
            ("depth", mixed, "0<amount", "--depth 1"),
            ("last", journal(-1, 2), "amount>0", ""),
            ("first", journal(1, -2) + next_month, "amount>0", ""),
            ("sort", journal(2, 0), "amount>0", "--sort amount"),
            ("invert", journal(-1, 2), "amount>0", "--invert"),
            ("threshold", journal(1, 2), "amount>1", ""),
            ("negative", journal(-1, -2), "amount<0", ""),
            ("initial-zero", journal(0, 2), "amount", ""),
            ("final-zero", journal(1, 0), "amount>0", ""),
            ("zero-counts", journal(0, 2), "amount>=0", ""),
            ("zero-balance", journal(0, 0), "amount==0", "--empty"),
            ("unit-equality", journal(1, 2), "amount!=1", ""),
            ("opposite", journal(1, -2, same=True), "amount>0", ""),
            ("non-strict", journal(1, -2, same=True), "amount>=0", ""),
        ):
            yield f"period-filter-{mode.split()[0].strip('-')}-{key}", data, [
                "reg", "-Mn", "Expenses", *flags.split(), *mode.split(), expr]

    # Without collapse the account can still have a multi-currency subtotal.
    # Its display predicate must see the balance rather than a placeholder.
    for report in ("-M", "-s"):
        for mode in ("show expr", "--display"):
            for expr in ("amount==0", "amount>0", "amount<0", "amount!=0", "amount>1"):
                key = f"subtotal-{report}-{mode}-{expr}"
                yield key, journal(1, 2, same=True), ["reg", report, "Expenses", *mode.split(), expr]

    # A collapsed scalar still exposes the original amount and the
    # independently inverted display_amount to the expression evaluator.
    scalar = journal(1, 2).replace(b"2 EUR", b"2 USD")
    for report in ("-M", "-Mn", "-s"):
        for mode in ("--display", "show expr"):
            for expr in ("a>0", "amount>0", "amount<0", "display_amount>0", "display_amount<0"):
                yield (f"invert-{report}-{mode}-{expr}", scalar,
                       ["reg", report, "--invert", *mode.split(), expr, "Expenses"])

    # Aliases use the same compound balance, but inversion changes only
    # display_amount. A bare zero must not match a nonzero group.
    for report in ("-M", "-s"):
        for field in ("a", "amount", "display_amount"):
            for expr in ("==0", ">0", "<0"):
                for flags in ([], ["--invert"]):
                    yield (f"compound-{report}-{field}-{expr}", journal(1, 2, same=True),
                           ["reg", report, "Expenses", *flags, "--display", field + expr])

    # Group predicates can contain nested and short-circuit expressions.
    for report in ("-M", "-s"):
        for flags in (["--display"], ["show", "expr"]):
            for expr in ("(amount==0)", "abs(amount)==0", "amount==0 & amount<=0",
                         "amount>0 & a!=0", "(display_amount>0)", "abs(amount)>0",
                         "a==0", "display_amount==0"):
                yield ("nested", journal(1, 2, same=True), ["reg", report, "Expenses", *flags, expr])
    data = b"""2024/01/01 One
    A   1 USD
    Equity
2024/01/02 Two
    A   2 EUR
    Equity
2024/01/03 Next
    B   -3 EUR
    Equity
"""
    for report in ("-M", "-s"):
        for expr in ("round(amount)<=0", "floor(amount)==0", "amount*2<0", "amount/2<0", "amount+0<0",
                     "amount!=total", "amount!=display_amount", "amount =~ /X/", "amount==display_amount",
                     "amount-amount==0", "amount*2>0", "abs(amount)>0", "-amount<0", "amount =~ /EUR/"):
            yield "derived-balance", data, ["reg", report, "A", "B", "--display", expr]
