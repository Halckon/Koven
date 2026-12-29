"""Compare standalone eval lot display and option state with pinned Ledger."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import sys

from ledger_call_checks import invoke


def checks():
    full = "{2 X {=3 USD} [2024/01/02] (batch)}"
    for option in ("--lots-actual", "--lots-fifo", "--lots-lifo"):
        for expr in (full, "str("+full+")", "str(strip("+full+"))", "str(scrub("+full+"))",
                     "lot_tag(strip("+full+"))", "lot_date(strip("+full+"))", "lot_price(strip("+full+"))",
                     "q="+full+";q*2", "top_amount(to_balance("+full+"))", full+" + 3 EUR",
                     "{3 X {{=2 USD}} [2024-02-03] (tag)}", "{2 X {=0 USD}}", "{1 X (注记)}",
                     "{1 X [2024/02/03]}", "{1 X}", "{1 X {2 USD}} + {1 X {=2 USD}}"):
            yield "display", [option, "eval", expr], 0
        yield "position", ["eval", option, full], 0
        yield "error", [option, "eval", "missing + "+full], 1
    for flags in ([], ["--lots"], ["--lots-actual"], ["--lots-fifo"], ["--lots-lifo"],
                  ["--lots-lifo", "--lots-fifo"], ["--lots-fifo", "--lot-notes"],
                  ["--lots-actual", "--lot-prices"], ["--lots-lifo", "--lots-actual"]):
        for expr in ("lots_actual, lots, lots_fifo, lots_lifo, lot_prices, lot_dates, lot_tags",
                     "options.lots_actual, options().lots_lifo, options.lots_fifo()",
                     "str(strip("+full+"*3))"):
            yield "options", [*flags, "eval", expr], 0
    # eval strips after evaluating the expression. A balance re-merges only
    # identical visible lots, while str() still sees the original components.
    for option in ("--lots-fifo", "--lots-lifo"):
        for value in ("{1 X (a)}+{2 X (b)}", "{3 X (a)}-{3 X (b)}", "{2 X (a)}+{3 X}",
                      "{1 X {=2 USD} (a)}+{2 X {=2 USD} (b)}", "{1 X {=2 USD} (a)}+{2 X {2 USD} (z)}",
                      "{2 X {10 USD} [2024/01/01] (a)}+{3 X {2 USD} [2024/01/02] (b)}",
                      "{1 X [2024/01/01] (a)}+{2 X [2024/01/02] (b)}",
                      "{1 X (a)}+{2 X (b)}+{3 EUR}"):
            for pattern in ("{}", "str({})", "str(strip({}))", "str(scrub({}))"):
                yield "balance", [option, "eval", pattern.format(value)], 0
        for expr in ("({1 X (a)}+{2 X (b)}, 2)", "top_amount({1 X (a)}+{2 X (b)})",
                     "str(top_amount(strip({1 X (a)}+{2 X (b)})))",
                     "v={1 X (a)}+{2 X (b)};strip(v);str(v)"):
            yield "balance-scope", [option, "eval", expr], 0
        for flag in ("--lot-notes", "--lots", "--lots-actual"):
            yield "tag-visible", [option, flag, "eval", "{1 X (a)}+{2 X (b)}"], 0
    # The marker belongs to the price even with whitespace after either opening delimiter.
    for raw in ("{2 X { = 3 USD }}", "{2 X {{ = 6 USD }}}"):
        for opt in ("--lots", "--lot-prices", "--lots-actual"):
            yield "fixed", [opt, "eval", raw], 0
        for expr in ("str("+raw+")", "x->"+raw, raw+" == {2 X {=3 USD}}"):
            yield "fixed", ["eval", expr], 0
        yield "fixed", ["eval", "missing + "+raw], 1


def check(reference, candidate, output):
    rows = []
    for group, argv, status in checks():
        ref = invoke(reference, argv)
        if ref[0] != status or (status == 0 and ref[2] != sha256(b"").hexdigest()):
            raise ValueError(("upstream result", argv, ref))
        actual = invoke(candidate, argv)
        rows.append(dict(group=group, argv=argv, reference=ref, candidate=actual, match=ref == actual))
    output.write_text(json.dumps(rows, indent=2)+"\n")
    bad = [row for row in rows if not row["match"]]
    print("Ledger lot eval", len(rows)-len(bad), "/", len(rows), Counter(row["group"] for row in bad))
    if len({tuple(r["argv"]) for r in rows}) != len(rows) or len(rows) != 173:
        raise ValueError("incomplete or duplicate lot cases")
    baseline = [[r["argv"], r["reference"]] for r in rows]
    digest = sha256(json.dumps(baseline, ensure_ascii=False, separators=(",", ":")).encode()).hexdigest()
    if digest != "1df491492cac2a43dd97b2ced3d58ed29fc102d03748afed426510bc3a67fbad":
        raise ValueError(("upstream results changed", digest))
    return int(bool(bad))


if __name__ == "__main__":
    sys.exit(check(*(Path(p).resolve() for p in sys.argv[1:])))
