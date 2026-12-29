"""Compare Ledger scoped prices against the pinned CLI and original .test output."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys


def cases(test):
    # Each selected upstream file has one direct command and no shell filters.
    for name in ("../baseline/dir-fixed", "cov4-directive-apply-fixed", "cov6-textdir-apply-rate", "coverage-apply-fixed",
                 "coverage-wave8-apply-rate", "coverage-wave9-apply-fixed", "coverage-wave10-textual-apply-fixed",
                 "coverage-wave11-apply-rate", "coverage-wave11-post-amount-annotated", "3340", "apply-end-keyword"):
        source, assertion = (test / (name + ".test")).read_text().split("\ntest ")
        cmd, expected = assertion.split("\n", 1)
        yield name, source + "\n", cmd, [0, expected.split("end test")[0], ""]

    def entry(day, amount, other=""):
        return f"2024/{day} Trade\n    Assets:Fund    {amount}\n    Equity    {other}\n\n"

    def scoped(text, rate="EUR $1.10"):
        return f"apply fixed {rate}\n{text}end apply fixed\n\n"

    # The directive creates a lot, never a dated P price. Closing the block
    # restores any shadowed price and leaves subsequent plain units unpriced.
    trade = entry("01/02", "10 EUR")
    later = entry("03/03", "-3 EUR")
    quotes = "P 2024/01/01 EUR $1.25\nP 2024/02/01 EUR $2.50\n\n"
    nested = scoped(trade + scoped(later, "EUR $4.25") + entry("03/04", "2 EUR"))
    other = scoped(scoped(trade + entry("02/03", "6 GBP"), "GBP $3.25"))
    for label, data in (
            ("implicit", scoped(trade)),
            ("reverse", scoped(entry("03/01", "-20 EUR"))),
            ("explicit", scoped(entry("03/01", "10 EUR", "-10 EUR"))),
            ("settled", scoped(entry("03/01", "10 EUR", "$-11.00"))),
            ("expiry", scoped(trade) + later),
            ("prices", quotes + scoped(trade + later)),
            ("outside", quotes + scoped(trade) + later),
            ("nested", nested + entry("04/05", "1 EUR")),
            ("distinct", other),
            ("unmatched", scoped(entry("01/01", "4 GBP"))),
            ("own price", scoped(entry("01/01", "4 EUR {=$3.25}"))),
            ("own date", scoped(entry("01/01", "4 EUR [2021/04/04]"))),
            ("own tag", scoped(entry("01/01", "4 EUR (trip)"))),
            ("trade", scoped(entry("01/01", "4 EUR @ $2.25"))),
            ("symbol", scoped(entry("01/01", '4 "Fund 2"'), '"Fund 2" 4.00 USD ; comment'))):
        for cmd in ("reg -X $", "bal -V", "bal --lot-prices", "print", "prices"):
            yield label, data, cmd, None
    # If the inferred leg comes first, print must retain the written second leg.
    reverse = trade.replace("Assets:Fund    10 EUR\n    Equity", "Assets:Fund\n    Equity    10 EUR")
    for cmd in ("print --explicit", "print --generated"):
        yield "counter order", scoped(trade), cmd, None
    for cmd in ("print", "print --explicit", "print --generated", "reg -X $"):
        yield "counter order", scoped(reverse), cmd, None
    # A price supplies fallback digits, not the spelling of an actual USD
    # posting, even when the lot appeared first or the block already ended.
    usd = "2024/01/01 Entry\n    Assets    5.00 USD\n    Equity\n"
    whole = usd.replace("5.00 USD", "5 USD")
    eur = usd.replace("5.00 USD", "5 EUR")
    start = "apply fixed EUR 1.00 USD\n"
    end = "end apply\n"
    for label, data in (
            ("after scope", start + end + usd),
            ("inside scope", start + usd + end),
            ("integral", start + end + whole),
            ("price only", start + eur + end),
            ("later amount", start + eur + end + usd),
            ("earlier amount", start + usd + eur + end),
            ("fractional quote", start.replace("1.00", "1.1234") + eur + end + usd),
            ("successive rates", scoped(eur, "EUR $1.0") + scoped(eur, "EUR $1.23"))):
        for cmd in ("reg", "bal", "print", "bal -V", "bal --lot-prices", "reg -X $", "reg -X USD", "bal -X USD"):
            yield label, data, cmd, None
    for directive in ("apply fixed", "apply rate", "apply fixed INVALID"):
        yield "invalid", directive + "\n", "reg", None


def invoke(exe, data, cmd):
    p = subprocess.run([exe, "--args-only", "--columns=80", "-f", "-", *cmd.split()],
                       input=data.encode(), capture_output=True, timeout=5)
    return [p.returncode, p.stdout.decode(), p.stderr.decode()]


def check(reference, candidate, output):
    rows = []
    for label, data, cmd, expected in cases(reference.parent.parent / "ledger/test/regress"):
        a, b = (invoke(app, data, cmd) for app in (reference, candidate))
        if expected is not None and expected != a:
            raise ValueError((label, expected, a))
        if label == "invalid":
            if a[0] != 1 or a[1] or not a[2]:
                raise ValueError((label, cmd, a))
        elif a[0] or a[2] or (not a[1] and cmd != "prices"):
            raise ValueError((label, cmd, a))
        rows.append(dict(label=label, input=sha256(data.encode()).hexdigest(), cmd=cmd,
                         match=a == b, reference=a, candidate=b))
    if len(rows) != 159 or len({(r["input"], r["cmd"]) for r in rows}) != len(rows):
        raise ValueError("incomplete or duplicate scoped price rows")
    failures = [(r["label"], r["cmd"]) for r in rows if not r["match"]]
    output.write_text(json.dumps(rows, indent=2) + "\n")
    print("scoped prices", len(rows) - len(failures), "/", len(rows), failures)
    return int(bool(failures))


if __name__ == "__main__":
    sys.exit(check(*(Path(arg).absolute() for arg in sys.argv[1:])))
