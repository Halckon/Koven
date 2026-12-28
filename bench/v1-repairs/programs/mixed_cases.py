"""Mixed original and collapsed transactions with revaluation and account ordering."""
from window_cases import SPLIT, QUOTE


def cases():
    reversed_split = SPLIT.replace(b"Expenses:A", b"Expenses:Z")
    two_units = SPLIT.replace(b"$1", b"1 AAA").replace(b"$2", b"2 AAA")
    two_prices = SPLIT.replace(b"$1", b"$1.00").replace(b"$2", b"$2.00")
    for name, report in (("short", ["-n"]), ("long", ["--collapse"])):
        for kind, prefix in (("units", two_units), ("cash", two_prices)):
            for mode, opts in (
                ("market", ["-V"]), ("exchange", ["-X", "$"]),
                ("unround", ["-V", "--unround"]), ("tail", ["-V", "--tail", "2"]),
                ("depth", ["-V", "--depth", "2"]),
            ):
                yield f"{name}-{kind}-{mode}", prefix + b"\n" + QUOTE, ["reg", *report, *opts, "Expenses"]
        for kind, opts in (("plain", []), ("period", ["-M"]), ("tail", ["--tail", "1"])):
            yield f"{name}-order-{kind}", reversed_split, ["reg", *report, "--depth", "2", *opts, "Expenses"]
