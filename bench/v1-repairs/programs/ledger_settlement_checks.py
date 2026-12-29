"""Replay historical unit prices and fee splits, isolating unsupported settlements."""
from hashlib import sha256
import json
from pathlib import Path
import sys

from terminal_checks import invoke


INVENTORY = "15d6d3dd5e25c5656f192f328fa9f7bb014e1d2a5f0823efb2b9c0cc0d35e423"
RATE = "2.653329339867"
TRADE = "2020-01-01 Trade\n    Stock  1 X @ " + RATE + " Y\n    Cash\n"
HISTORY = ["reg", "-H", "-X", "Z"]
EUR = ["reg", "-X", "EUR", "-H"]
FILTER = "commodity == 'EUR'"


def cases(fixture):
    for rate in (RATE, "2.000000000001", "1.0000000000", "0.65432198765432109",
                 "1.25000000000", "0.3842996351142"):
        for units in ("1", "2", "-1"):
            source = TRADE.replace(RATE, rate).replace("1 X", units + " X")
            for i, flags in enumerate(([], ["-X", "Z"], ["-X", "Y"], ["-X", "Z", "-l", "commodity == 'Y'"],
                                       ["-X", "Z", "-d", "commodity == 'Y'"])):
                yield f"trade-{rate}-{units}-{i}", source, ["reg", "-H", *flags], None

    source = fixture.read_text().split("\ntest ", 1)[0] + "\n"
    for rate in (RATE, "2.500000000000", "2.000000000000", "2.000000000001",
                 "0.44000000000", "0.000000123456"):
        for i, args in enumerate((EUR, [*EUR, "-d", FILTER], [*EUR, "-d", "commodity == ''"],
                                  [*EUR, "-l", FILTER], ["reg", "-H", "-X", "GBP"])):
            # Below the published GBP unit, pricing in GBP must not silently round to zero.
            reject = "unpublished historical unit price" if rate == "0.000000123456" and "GBP" in args else None
            yield f"717-{rate}-{i}", source.replace(RATE, rate), args, reject

    for value in ("2.83", "-2.83", "2.80", "1.01", "0.01", "2.85", "4.99"):
        debit = value[1:] if value.startswith("-") else "-" + value
        for divisor in (2, 3):
            source = (f"2011-01-10 * Fee\n    Liabilities:Credit Card    {debit} EUR\n"
                      f"    Expenses:Fees              ({value}/{divisor} EUR)\n    Assets:Receivable\n")
            for i, args in enumerate((["reg"], ["reg", "-H"], EUR, [*EUR, "-l", FILTER], [*EUR, "-d", FILTER])):
                yield f"fee-{value}-{divisor}-{i}", source, args, None


def guards():
    precision = "unit price without settlement precision"
    settlement = "unit price settlement"
    for key, source, reason in (
        ("fractional", TRADE.replace("1 X", "3.10 X"), precision),
        ("large", TRADE.replace("1 X", "100000000 X"), "conversion ratio range"),
        ("repeated", TRADE + TRADE.replace("01-01", "01-02"), settlement),
        ("chained", "P 2019-01-01 Y 1.1 Z\n" + TRADE, "unit price chain"),
        ("new-scale", TRADE + "2020-01-02 Next\n    Cash  1.12 Y\n    Gross\n", settlement),
        ("multileg", TRADE.replace("    Cash", "    Extra  2 A\n    Cash"), settlement),
        ("too-wide", TRADE.replace(RATE, "0.1234567891234567891"), "precision over eighteen decimals"),
        ("price-zero", TRADE.replace(RATE, "0.000000000000"), "unit price"),
        ("wide-unit", TRADE.replace("1 X", "1.000000000001 X"), "precision over nine decimals"),
        ("zero-quantity", TRADE.replace("1 X", "0 X"), precision),
        ("explicit", TRADE.replace("Cash", "Cash  -2.65 Y"), settlement),
    ):
        yield key, source, HISTORY, reason
    for flags in (["--amount", "1"], ["--total", "amount"], ["--unround"]):
        yield flags[0], TRADE, [*HISTORY, *flags], "unit price option " + flags[0]
    yield "display", TRADE, [*HISTORY, "--display", "amount > 0"], "unit price filter"
    yield "second-target", TRADE, [*HISTORY, "-X", "X"], precision
    # A simple commodity predicate is supported, but extra conditions must not be discarded.
    for flag in ("-l", "-d"):
        for quote in ("'", '"'):
            test = f"commodity == {quote}Y{quote}"
            query = f"{test} and amount == -2.653329340 Y and {test}"
            yield f"compound{flag}-{quote}", TRADE, [*HISTORY, flag, query], "unit price filter"


def summary(status, stdout, stderr):
    return dict(exit=status, stdout=sha256(stdout).hexdigest(), stderr=sha256(stderr).hexdigest())


def check(reference, candidate, output):
    fixture = reference.parent.parent / "ledger/test/regress/717.test"
    comparisons, rejections = {}, {}
    seen = set()
    failures = []
    for key, source, args, reason in [*cases(fixture), *guards()]:
        data = source.encode()
        identity = sha256(data).hexdigest(), tuple(args)
        if identity in seen or key in comparisons or key in rejections:
            raise ValueError(("duplicate settlement case", key))
        seen.add(identity)
        expected = invoke(reference, data, args)
        actual = invoke(candidate, data, args)
        if expected[0] or expected[2]:
            raise ValueError(("invalid Ledger reference", key, expected))
        target = (64, b"", f"unsupported: {reason}\n".encode()) if reason else expected
        if actual != target:
            failures.append(key)
        rows = rejections if reason else comparisons
        rows[key] = dict(source=identity[0], argv=args, reference=summary(*expected),
                         actual=summary(*actual), match=actual == target)
        if reason:
            rows[key]["reason"] = reason
    inventory = sha256(json.dumps(sorted(seen), separators=(",", ":")).encode()).hexdigest()
    if inventory != INVENTORY:
        raise ValueError(("unexpected historical settlement inventory", inventory))
    output.write_text(json.dumps(dict(inventory=inventory, comparisons=comparisons,
                                      rejections=rejections), indent=2) + "\n")
    print("historical settlements", len(comparisons), "rejection controls", len(rejections), "failed", failures)
    return int(len(comparisons) != 189 or len(rejections) != 21 or bool(failures))


if __name__ == "__main__":
    sys.exit(check(*map(Path, sys.argv[1:])))
