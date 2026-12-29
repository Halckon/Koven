"""Register scale inferred from P directives and first quotes of collapsed holdings."""

SPLIT = b"2024/01/01 Buy\n    Expenses:A    $1\n    Expenses:B    $2\n    Cash\n"
QUOTE = (b"2024/01/01 Buy\n    Expenses:A    1 AAA\n    Cash\n\nP 2024/01/02 AAA $1.10\n\n"
         b"2024/01/03 Buy\n    Expenses:A    1 AAA\n    Cash\n")


def cases():
    mixed = SPLIT + b"\n" + QUOTE
    units = SPLIT.replace(b"$1", b"1 AAA").replace(b"$2", b"2 AAA")
    zero = units + b"\n" + QUOTE.replace(b"$1.10", b"$0.00")
    for key, flags in (("detail", "-n --depth 2"), ("month", "-Mn"), ("month-detail", "-Mn --depth 2")):
        yield "quote-" + key, mixed, ["reg", *flags.split(), "Expenses"]
    for mode, flags in (("market", ["-V"]), ("exchange", ["-X", "$"])):
        for key, data, extra in (
            ("integer", mixed, []), ("integer-detail", mixed, ["--depth", "2"]),
            ("zero", zero, []), ("zero-detail", zero, ["--depth", "2"]),
            ("zero-empty", zero, ["--empty"]), ("zero-unround", zero, ["--unround"]),
            ("zero-last", zero, ["--tail", "1"]),
            ("recover", zero + b"\nP 2024/01/03 AAA $1.50\n", []),
            ("recover-detail", zero + b"\nP 2024/01/03 AAA $1.50\n", ["--depth", "2"]),
            ("cash-zero", mixed.replace(b"$1.10", b"$0.00"), []),
        ):
            yield f"quote-{mode}-{key}", data, ["reg", "-n", *flags, *extra, "Expenses"]
    for key, data in (
        ("earlier", b"P 2024/01/02 AAA $1.10\n\n" + SPLIT),
        ("first", mixed + b"\nP 2024/01/04 AAA $1.234\n"),
        ("decimal", mixed.replace(b"$2", b"$2.1")),
        ("later", mixed + b"\n2024/01/04 Cash\n    Expenses:A    $1.2\n    Cash\n"),
        ("default", b"D $1\n" + mixed), ("locked", b"commodity $\n    format $1\n" + mixed),
        ("no-market", b"N $\n" + mixed), ("source", b"P 2023/01/01 $ 1 EUR\n" + mixed),
        ("suffix", SPLIT.replace(b"$1", b"1 EUR").replace(b"$2", b"2 EUR") + b"\nP 2024/01/02 AAA 1.10 EUR\n"),
        ("virtual", SPLIT.replace(b"Expenses:A", b"(Expenses:A)") + b"\nP 2024/01/02 AAA $1.10\n"),
    ):
        yield "quote-scale-" + key, data, ["reg", "-n", "Expenses"]
