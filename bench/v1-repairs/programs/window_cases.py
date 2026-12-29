"""Transaction truncation, explicit depth and original posting detail under -n."""

SINGLE = b"2024/01/01 Buy\n    Expenses:A    $1\n    Cash\n\n2024/01/02 Buy\n    Expenses:A    $2\n    Cash\n"
SPLIT = b"2024/01/01 Buy\n    Expenses:A    $1\n    Expenses:B    $2\n    Cash\n"
DATED = b"2024/01/01 Buy\n    Expenses:A    $1   ; [2024/01/09]\n    Cash\n"
CLEARED = DATED.replace(b" Buy", b" * (42) Buy")
VIRTUAL = b"2024/01/01 * (42) Buy\n    (Expenses:A)    $1   ; [2024/01/09]\n"
DETAIL = ["-F", r"%D|%A|%C|%X|%t|%T\n"]
QUOTE = b"2024/01/01 Buy\n    Expenses:A    1 AAA\n    Cash\n\nP 2024/01/02 AAA $1.10\n\n2024/01/03 Buy\n    Expenses:A    1 AAA\n    Cash\n"


def cases():
    second = SPLIT.replace(b"01/01", b"02/02")
    periods = SPLIT + b"\n" + second
    for mode, flags in (("short", ["-n"]), ("long", ["--collapse"]),
                        ("monthly", ["-Mn"]), ("monthly-long", ["--monthly", "--collapse"])):
        base = ["reg", *flags]
        for key, data in (("two", SINGLE), ("periods", periods), ("currency", SPLIT + b"\n" +
                        second.replace(b"$2", b"2 EUR"))):
            for window in ("--head", "--tail"):
                yield f"{mode}-{key}-{window[2:]}", data, [*base, window, "1", "Expenses"]
        for key, data, depth in (
            ("detail", SPLIT, "2"), ("parent", SPLIT, "1"), ("root", DATED, "0"),
            ("detail-head", periods, "2"), ("detail-tail", periods, "2"),
        ):
            args = [*base, "--depth", depth]
            if "-" in key:
                args.extend(["--" + key.split("-")[1], "1"])
            yield f"{mode}-{key}", data, args + ["Expenses"]
        for key, data, extra in (
            ("date", DATED, []), ("later", DATED.replace(b"01/09", b"02/09"), []),
            ("status", CLEARED, DETAIL), ("virtual", VIRTUAL, []),
            ("mixed", SPLIT + b"\n" + CLEARED, DETAIL), ("mixed-tail", SPLIT + b"\n" + CLEARED, ["--tail", "1", *DETAIL]),
            ("depth-date", CLEARED, ["--depth", "2", *DETAIL]),
            ("quote", QUOTE, ["-V"]), ("unround", QUOTE, ["-V", "--unround"]), ("exchange", QUOTE, ["-X", "$"]),
        ):
            yield f"{mode}-{key}", data, base + extra + ["Expenses"]
