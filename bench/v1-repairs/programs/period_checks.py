"""Check Ledger report aggregation by raw journal, argv, exit and both output streams."""
from hashlib import sha256
import json
from pathlib import Path
from itertools import product
import sys
from terminal_checks import invoke
from period_cases import cases as period
from compound_cases import cases as compound
from window_cases import cases as window, QUOTE, SINGLE, DATED, VIRTUAL
from mixed_cases import cases as mixed
from basis_cases import cases as basis
from quote_cases import cases as quotes
from recovery_cases import cases as recovery
from filter_cases import cases as predicates


def virtuals():
    # Reverse insertion order to check that bracket semantics follow the
    # posting kind, not the last row for this account in a period.
    entries = {"r": "    Expenses:A    $1\n    Cash",
               "v": "    (Expenses:A)    $1",
               "b": "    [Expenses:A]    $1\n    [Cash]"}
    kinds = ("r", "v", "b", "rv", "vr", "rb", "br", "vb", "bv", "rvb", "vv", "bb")
    for order in kinds:
        data = "".join(f"2024/01/0{i} Buy\n{entries[k]}\n\n" for i, k in enumerate(order, 1))
        for flags in ("-M", "-Mn", "-Mn --depth 1", "-Mn --depth 2", "-Mn --depth 0"):
            yield "virtual-" + order, data.encode(), ["reg", *flags.split(), "Expenses"]


def cases(test):
    def journal(name):
        return (test / (name + ".test")).read_bytes().split(b"\ntest ")[0] + b"\n"
    source = journal("regress/792")
    yield from period(source)
    yield from compound(source)
    yield from window()
    yield from mixed()
    yield from quotes()
    yield from basis()
    yield from predicates()
    yield from virtuals()
    yield "virtual-mixed", VIRTUAL + b"\n" + SINGLE, ["reg", "-Mn", "Expenses"]
    yield "virtual-depth", VIRTUAL + b"\n" + SINGLE, ["reg", "-Mn", "--depth", "2", "Expenses"]
    for name in ("baseline/opt-wide", "regress/792"):
        data = journal(name)
        reports = ("reg", "bal") if name.startswith("baseline") else ("reg -Mn Expenses", "reg -B -X $ -Mn Expenses")
        for cmd, flags in product(reports, ("--wide", "-w", "--columns=68 --wide", "-w --columns 80",
                                           "--wide --columns=106", "--columns 90 -w --columns 80", "-w -w")):
            yield name + cmd + flags, data, [*cmd.split(), *flags.split()]
    for data, n, flag, mode in product((QUOTE, SINGLE, DATED), range(4), ("-n", "--collapse"),
                                      ("-V", "-V --unround", "-X $", "")):
        yield "depth", data, ["reg", flag, "--depth", str(n), *mode.split(), "Expenses"]

    yield from recovery()


def check(up, app, output):
    rows = []
    seen = set()
    for key, data, args in cases(up / "ledger/test"):
        digest = sha256(data).hexdigest()
        identity = digest, tuple(args)
        if identity in seen:
            continue
        seen.add(identity)
        expected = invoke(up / "bin/ledger", data, args)
        actual = invoke(app, data, args)
        if expected[0] != int("--no-subtotal" in args):
            raise ValueError(("unexpected reference exit", key, args, expected))
        rows.append(dict(group=key, input=digest, argv=args, exit=expected[0],
                         stdout=sha256(expected[1]).hexdigest(), stderr=sha256(expected[2]).hexdigest(),
                         match=expected == actual))
    output.write_text(json.dumps(rows, indent=2) + "\n")
    failures = [(r["group"], r["argv"]) for r in rows if not r["match"]]
    print("period reports", len(rows) - len(failures), "/", len(rows), failures[:8])
    return int(len(rows) != 928 or bool(failures))


if __name__ == "__main__":
    sys.exit(check(*(Path(p).resolve() for p in sys.argv[1:])))
