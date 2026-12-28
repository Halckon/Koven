"""Multi-commodity controls using the journal portion of regress/792.test."""


def cases(journal: bytes):
    mixed = journal.replace(b"2013/03/", b"2013/01/")
    single = mixed
    for name in (b"Travel", b"Dining", b"Food"):
        single = single.replace(b"Expenses:" + name, b"Expenses:Snacks")
    for data_name, data in (("mixed", mixed), ("single", single)):
        for mode, flags in (
            ("monthly", ["-Mn"]),
            ("yearly", ["-Yn"]),
            ("monthly-long", ["--monthly", "--collapse"]),
            ("yearly-long", ["--yearly", "--collapse"]),
            ("depth", ["-Mn", "--depth", "1"]),
            ("detail", ["-Mn", "--depth", "2"]),
            ("invert", ["-Mn", "--invert"]),
            ("color", ["-Mn", "--invert", "--force-color"]),
            ("format", ["-Mn", "--format", r"%A|%t|%T\n"]),
            ("year-format", ["-Yn", "--format", r"%A|%t|%T\n"]),
        ):
            yield f"{data_name}-{mode}", data, ["reg", *flags, "Expenses"]
    for name, data, flags in (
        ("year", journal, ["-Yn", "Expenses"]),
        ("year-filter", journal, ["-Yn", "Food"]),
        ("year-net", journal, ["-Yn"]),
        ("month-filter", mixed, ["-Mn", "Food"]),
        ("month-net", mixed, ["-Mn"]),
    ):
        yield name, data, ["reg", *flags]

    # A zero account still participates in the collapse. Opposite amounts
    # cancel only within one commodity, and never cancel a third commodity.
    for name, source, account, value in (
        ("third", mixed, "Gift", "4 CHF"),
        ("cancel", mixed, "Dining", "$-80.00"),
        ("zero", single, "Nope", "$0.00"),
        ("zero-last", single, "Zoo", "$0.00"),
    ):
        extra = f"\n2013/01/16 Extra\n    Expenses:{account}     {value}\n    Assets:Cash\n"
        for mode in ("-Mn", "-Yn"):
            yield f"{name}-{mode[1:]}", source + extra.encode(), ["reg", mode, "Expenses"]
    yield "scalar-color", journal, ["reg", "-Mn", "--force-color", "Expenses"]
