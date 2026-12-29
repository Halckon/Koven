"""Ledger regress/792 and controls for short report options."""

def cases(journal: bytes):
    for mode, flags in (("units", []), ("cost", ["-B", "-X", "$"])):
        for name, report in (
            ("bundle", ["-Mn"]),
            ("reverse", ["-nM"]),
            ("separate", ["-M", "-n"]),
            ("long", ["--monthly", "--collapse"]),
            ("mixed", ["--monthly", "-n"]),
            ("by-account", ["-M"]),
            ("illegal", ["--monthly", "--no-subtotal"]),
        ):
            yield f"{mode}-{name}", journal, ["reg", *flags, *report, "Expenses"]
        for name, account in (("single", "Food"), ("none", "Unknown")):
            yield f"{mode}-{name}", journal, ["reg", *flags, "-Mn", account]
    for name, flags in (
        ("leading", "-Mn reg Expenses"),
        ("three", "reg -MnB -X $ Expenses"),
        ("value-first", "reg -BXMn $ Expenses"),
        ("value-last", "reg -MnBX $ Expenses"),
        ("daily", "reg -Dn Expenses"),
        ("weekly", "reg -Wn Expenses"),
        ("period", "reg -p monthly -n Expenses"),
        ("plain", "reg -n Expenses"),
        ("balance", "bal -n Expenses"),
        ("illegal", "reg --no-subtotal Expenses"),
        ("value-literal", "reg -F -Mn Expenses"),
    ):
        yield name, journal, flags.split()
    # Multiple postings in the same account still give one period subtotal.
    repeat = journal.replace(b"Expenses:Dining", b"Expenses:Snacks").replace(b"Expenses:Food", b"Expenses:Snacks")
    yield "same-account", repeat, ["reg", "-Mn", "Expenses"]
    # Conversion to one report commodity happens before collapse.
    mixed = journal.replace(b"2013/03/", b"2013/01/")
    yield "mixed-cost", mixed, ["reg", "-B", "-X", "$", "-Mn", "Expenses"]
    yield "year-cost", journal, ["reg", "-B", "-X", "$", "-Yn", "Expenses"]

    # Plot totals are zero for balances which cannot be reduced to one unit.
    for mode in ("-Mn", "-M", "-Yn", "-s", "-n", ""):
        for plot in ("-j", "-J"):
            yield f"plot-{mode}-{plot}", journal, ["reg", *mode.split(), "Expenses", plot]
