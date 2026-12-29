"""Check state across Ledger xact lines and preservation of explicitly named lots."""
import json
from pathlib import Path
import sys
import tempfile

from ledger_lot_checks import digest, evidence, run


def cases():
    explicit = b"""2024/01/01 Buy
    Assets:B    1 AAPL @ $5
    Cash

2024/01/15 Sell
    Assets:B    -1 AAPL {$5} [2024/01/01] @ $6
    Cash
"""
    for policy in ("fifo", "lifo"):
        yield explicit, ["--lot-matching", policy, "print"], "", b""
    for op, price in (("@", "$9.50"), ("(@)", "$9.50"), ("@@", "$32.05"), ("(@@)", "$32.05")):
        for buy in ("{$4} [2020-02-01] (red)", "@ $4", "[2020-02-01] @ $4"):
            journal = f"""2024/02/01 Buy
    Assets:Stock    2.0 AAPL {buy}
    Assets:Cash

2024/02/02 Buy
    Assets:Stock    1 AAPL {{$6}} [2020/02/02] (blue)
    Assets:Cash

2024/02/03 Sell
    Assets:Stock    -4 AAPL {op} {price}  ; Trade: T1
    Assets:Cash
""".encode()
            for policy in ("fifo", "lifo"):
                yield journal, ["print", "--lot-matching", policy], "", b""

    opening = b"""2024/01/15 Buy First Lot
    Assets:Brokerage         10 AAPL {$150.00} [2024/01/15]
    Assets:Cash          $-1500.00

2024/02/15 Buy Second Lot
    Assets:Brokerage          5 AAPL {$160.00} [2024/02/15]
    Assets:Cash           $-800.00
"""
    base = ["2024/04/01", "Buy First", "Assets:Brokerage", "--", "-12", "AAPL"]
    for policy in ("fifo", "lifo", "none"):
        for cost in ([], ["@", "$180"], ["@@", "$2160"]):
            yield opening, ["xact", "--lot-matching", policy, *base, *cost, "Assets:Cash"], "", b""
    # The policy can be set without drafting, and -- may precede the verb.
    sell = '2024/04/01 "Buy First" Assets:Brokerage -- -1 AAPL Assets:Cash\n'
    yield opening, [], 'xact --lot-matching lifo\nxact ' + sell, b""
    for setting in ("--lot-matching lifo", "--lot-matching=lifo", "--lot-matching none"):
        yield opening, ["--lot-matching", "fifo"], setting + "\nxact " + sell, b""
    yield opening, [], '--lot-matching fifo -- xact ' + sell.replace("-- ", ""), b""
    yield opening, ["--lot-matching", "fifo", "--", "xact", *base[:3], *base[4:], "Assets:Cash"], "", b""
    for args in (["--script"], ["--script="], ["--script", ""]):
        yield opening, args, "", b"No argument provided for --script"
    yield opening, ["--script", "--lot-matching", "fifo"], "", b"Could not open script file '--lot-matching'"
    # A sale copied from the journal uses the established currency precision.
    for trade in ("@ $180", "@@ $540"):
        sale = f"\n2024/03/01 Sale\n    Assets:Brokerage    -3 AAPL {trade}\n    Assets:Cash\n"
        yield opening + sale.encode(), ["--lot-matching", "fifo", "xact", "2024/04/01", "Sale"], "", b""
    # A copied draft retains the original offset, even if it printed blank.
    again = 'xact 2024/04/03 "Buy First"\n'
    for quantity in ("-1", "-12", "-20"):
        line = 'xact --lot-matching fifo ' + sell.replace("-1", quantity)
        yield opening, [], line + again, b"Transaction does not balance"
    paid = 'xact --lot-matching fifo ' + sell.replace("AAPL", "AAPL @ $180")
    yield opening, [], paid + again, b""
    yield opening, [], 'xact --lot-matching fifo 2024/04/01 "Buy First" Assets:Brokerage -- -9 AAPL Assets:Cash\nxact 2024/04/02 "Buy First" Assets:Brokerage -- -3 AAPL Assets:Cash\nxact 2024/04/03 "Buy First" Assets:Brokerage -- -5 AAPL Assets:Cash\n', b""
    yield opening, [], '# start with the newest lot\nxact --lot-matching=lifo 2024/04/01 \'Buy First\' Assets:Brokerage -- -2 AAPL Assets:Cash\n\nxact 2024/04/02 Buy\\ First Assets:Brokerage -- -4 AAPL Assets:Cash\nxact --lot-matching none 2024/04/03 "Buy First" Assets:Brokerage -- -2 AAPL Assets:Cash\nxact 2024/04/04 "Buy First" Assets:Brokerage -- -1 AAPL Assets:Cash\n', b""
    yield opening, ['--lot-matching', 'lifo'], 'xact 2024/04/01 "Buy First" Assets:Brokerage -- -2 AAPL Assets:Cash\nxact 2024/04/02 "Buy First" Assets:Brokerage -- -4 AAPL Assets:Cash\n', b""


def check(candidate, reference, output):
    env = {"LC_ALL": "C", "TZ": "America/Chicago", "PATH": "/usr/bin:/bin"}
    rows = []
    with tempfile.TemporaryDirectory() as folder:
        path = Path(folder)/"commands"
        journal = Path(folder)/"journal"
        for data, args, script, error in cases():
            journal.write_bytes(data)
            argv = ["--args-only", "--columns=80", "--now=2024/06/15", "-f", journal, *args]
            if script:
                path.write_text(script)
                argv += ["--script", path]
            ref, actual = (run(exe, argv, b"", env) for exe in (reference, candidate))
            if (ref[0] != int(bool(error)) or error not in ref[2] or
                    (not error and (not ref[1] or ref[2])) or actual[0] < 0):
                raise ValueError((args, ref, actual))
            if ref != actual:
                print(len(rows), args, ref, actual)
            rows.append(dict(source=digest(data), args=args, script=digest(script.encode()),
                             reference=evidence(ref), candidate=evidence(actual), match=ref == actual))
    with output.open("x") as out:
        json.dump(rows, out, indent=2)
        out.write("\n")
    print("print and drafts", sum(r["match"] for r in rows), "/", len(rows))
    return int(len(rows) != 54 or any(not r["match"] for r in rows))


if __name__ == "__main__":
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
