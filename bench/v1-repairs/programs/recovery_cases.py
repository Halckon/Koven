"""Intermediate price dates come from the preceding period's valued balance."""


def cases():
    rates = b"""P 2024/01/01 AAA $1
P 2024/02/01 AAA $0
P 2024/04/01 AAA $3

"""
    opening = b"""2024/01/05 Buy
    Assets:A    1 AAA
    Cash

"""
    buy = opening.replace(b"01/05", b"03/05").replace(b"1 AAA", b"2 AAA")
    later = opening.replace(b"01/05", b"05/05").replace(b"1 AAA", b"4 AAA")
    zero = rates + opening + buy
    continued = zero + later
    first = rates.split(b"\n", 1)[1] + opening + buy
    for name, data, extra in (
        ("terminal", zero, ""), ("again", continued, ""),
        ("first-zero", first, ""), ("first-again", first + later, ""),
        ("no-prior", rates + buy + later, ""),
        ("two-prices", continued + b"P 2024/05/01 AAA $6\n", ""),
        ("later-price", continued + b"P 2024/06/01 AAA $6\n", ""),
        ("no-rounding", continued, "--no-rounding"),
        ("hidden", continued, "--no-revalued"), ("last", continued, "--tail 1"),
        ("weekly", continued, "-W"), ("daily", continued, "-D"),
        ("closed", continued.replace(b"2 AAA", b"-1 AAA"), ""),
        ("cash", continued.replace(b"2 AAA", b"$2"), ""),
        ("no-trade", rates + opening + later, ""),
        ("before-recovery", zero, "--end 2024/04/01"),
        ("after-recovery", zero, "--end 2024/04/15"),
        ("out-of-order", rates + later + buy + opening, ""),
    ):
        for mode in ("-V", "-X $", "-B -X $"):
            for period in ("-M", "-Mn"):
                yield "recovery-" + name, data, [
                    "--now=2024/12/31", "reg", period, *mode.split(), *extra.split(), "Assets"]
    for flags in ("-D", "-W", "-D -M", "-W -M", "-D -M -D", "-W -M -W", "-MWn", "--monthly --daily"):
        yield "recovery-interval", continued, ["--now=2024/12/31", "reg", *flags.split(), "-V", "Assets"]
    for name, data in (
        ("terminal", zero), ("later", continued), ("no-prior", rates + buy + later),
        ("same-period", continued.replace(b"05/05", b"04/05")),
        ("two-prices", continued + b"P 2024/05/01 AAA $6\n"),
    ):
        for mode in ("-V", "-X $"):
            for plot in ("-j", "-J"):
                yield "recovery-plot-" + name, data, [
                    "--now=2024/12/31", "reg", "-Mn", *mode.split(), plot, "Assets"]
    for name, data, extra in (
        ("gap", continued, ""), ("first", first + later, ""),
        ("closing", zero, "--end 2024/06/01"),
        ("twice", continued + b"P 2024/04/21 AAA $5\n", ""),
        ("initial", rates + buy + later, ""),
        ("adjacent", continued.replace(b"05/05", b"04/05"), ""),
    ):
        for mode in ("-V", "-X $"):
            yield "recovery-empty-" + name, data, [
                "--now=2024/12/31", "reg", "-Mn", *mode.split(), "--empty", *extra.split(), "Assets"]
    for name, data in (
        ("terminal", zero), ("later", continued), ("first", first + later),
        ("no-prior", rates + buy + later), ("no-trade", rates + opening + later),
    ):
        for mode in ("-V", "-X $"):
            yield "recovery-only-" + name, data, [
                "--now=2024/12/31", "reg", "-Mn", *mode.split(), "--revalued-only", "Assets"]
    # When one holding switches from units to money on the same day
    # another is repriced, the latter still contributes its own delta.
    aaa = b"P 2024/01/01 AAA $1\nP 2024/02/01 AAA $2\nP 2024/04/01 AAA $3\n"
    bbb = b"P 2024/01/01 BBB $3\nP 2024/02/01 BBB $2\nP 2024/04/01 BBB $1\n"
    both = (opening.replace(b"1 AAA", b"2 BBB") + opening + buy + later).replace(b"Assets:A", b"Assets")
    for prices in (aaa.split(b"\n", 1)[1] + bbb, aaa + bbb.split(b"\n", 1)[1]):
        for extra in ("", "--empty"):
            for other in (b"", b"P 2024/02/01 ZZZ $0\n"):
                yield "recovery-mixed-first", other + prices + b"\n" + both, [
                    "--now=2024/12/31", "reg", "-M", "-V", *extra.split(), "-j", "Assets"]
    single = aaa.split(b"\n", 1)[1] + b"\n" + opening.replace(b"Assets:A", b"Assets")
    for end in ("2024/04/01", "2024/06/01"):
        yield "recovery-nonzero", single, [
            "--now=2024/12/31", "reg", "-M", "-V", "--empty", "--end", end, "-j", "Assets"]
    # A zero first quote still clears the unpriced units even if another
    # holding in the same period already accounts for a nonzero change.
    for prices in (aaa.split(b"\n", 1)[1].replace(b"$2", b"$0") + bbb,
                   aaa + bbb.split(b"\n", 1)[1].replace(b"$2", b"$0")):
        for extra in ("", "--empty"):
            yield "recovery-mixed-zero", prices + b"\n" + both, [
                "--now=2024/12/31", "reg", "-M", "-V", *extra.split(), "Assets"]
    # A cost already displayed by -X must not be removed as raw units.
    for lot, quote in ((b"{$0}", b"$0"), (b"@ $0", b"$0"), (b"{=$2}", b"$0"), (b"{$2}", b"$2")):
        cost = opening.replace(b"1 AAA", b"1 AAA " + lot)
        prices = rates.split(b"\n", 1)[1].replace(b"$0", quote)
        for flags in ("", "--tail 1", "--no-revalued"):
            yield "recovery-priced", prices + cost + buy + later, [
                "--now=2024/12/31", "reg", "-M", "-X", "$", *flags.split(), "Assets"]
    for data in (first.split(b"2024/03/05", 1)[0],
                 first.replace(opening, opening.replace(b"1 AAA", b"$1") + opening)):
        yield "recovery-plot-end", data, [
            "--now=2024/12/31", "reg", "-M", "-V", "--empty", "-j", "--end", "2024/04/01", "Assets"]

    # Inverted subtotals change direction again for generated rows.
    # Reconcile at the next nonzero amount, retaining first-quote lots.
    regular = continued.replace(b"$0", b"$2")
    unpriced = first.replace(b"$0", b"$2") + later
    mixed_lot = rates.split(b"\n", 2)[2] + opening.replace(b"1 AAA", b"1 AAA {$2}") + buy + later
    for name, data, extra in (
        ("mixed-lot", mixed_lot, "--tail 1"),
        ("ordinary", regular, ""), ("terminal", zero, ""), ("deferred", continued, ""),
        ("first", unpriced, ""), ("switch", first + later, ""),
        ("trade", (first + later).replace(b"    1 AAA", b"    1 AAA @ $2"), ""),
        ("fixed", (first + later).replace(b"    1 AAA", b"    1 AAA {=$2}"), ""),
        ("lot", (first + later).replace(b"    1 AAA", b"    1 AAA {$2}"), ""),
        ("same", unpriced.replace(b"    1 AAA", b"    1 AAA {$2}"), "--empty"),
        ("negative", regular.replace(b"    1 AAA", b"    -5 AAA"), "--tail 1"),
        ("only", regular, "--revalued-only"), ("hidden", unpriced, "--no-revalued"),
        ("second", regular + b"P 2024/04/12 AAA $5\n", "--no-rounding"),
        ("empty", unpriced.replace(b"    1 AAA", b"    1 AAA {$0}"), ""),
    ):
        for mode in ("-V", "-X $", "-B -X $", "-V -X $", "-X $ -V"):
            yield "recovery-invert-" + name, data, [
                "--now=2024/12/31", "reg", "-M", *mode.split(), "--invert", *extra.split(), "Assets"]

    # -X can use a cost before the first market quote only for a scalar.
    # A subtotal and its running balance may become compound separately.
    lots = b"""P 2024/02/15 AAA $5
P 2024/02/15 BBB $2
2024/01/02 Buy
    Assets:A    1 AAA {$2}
    Equity

2024/01/03 Buy
    Assets:A    1 BBB {$2}
    Equity

2024/03/01 Buy
    Assets:A    $3
    Equity

"""
    for name, data in (
        ("different", lots), ("same", lots.replace(b"BBB {", b"AAA {")),
        ("cost", lots.replace(b"BBB {$2}", b"AAA {$3}")),
        ("cash", lots.replace(b"1 BBB {$2}", b"$1")),
        ("bare", lots.replace(b"1 BBB {$2}", b"2 AAA")),
        ("fixed", lots.replace(b"BBB {$2}", b"BBB {=$2}")),
        ("price", lots.replace(b"BBB {$2}", b"BBB @ $2")),
        ("account", lots.replace(b"Assets:A    1 BBB", b"Assets:B    1 BBB")),
        ("later", lots.replace(b"01/03", b"02/03").replace(b"02/15", b"03/15")),
        ("already", lots.replace(b"02/15", b"01/01")),
    ):
        for extra in ("", "--empty", "--no-revalued", "--revalued-only"):
            yield "lot-invert-" + name, data, [
                "--now=2024/12/31", "reg", "-M", "-X", "$", "--invert", *extra.split(), "Assets"]
    for price in (b"$0", b"$2"):
        cost = opening.replace(b"1 AAA", b"1 AAA {" + price + b"}")
        for extra in ("", "--empty", "--no-revalued", "--revalued-only"):
            yield "lot-invert-later-bare", mixed_lot.replace(
                opening.replace(b"1 AAA", b"1 AAA {$2}"), cost), [
                "--now=2024/12/31", "reg", "-M", "-X", "$", "--invert", *extra.split(), "Assets"]
    same = lots.replace(b"BBB {", b"AAA {").replace(b"Assets:A    1 AAA", b"Assets:B    1 AAA", 1)
    yield "lot-invert-collapsed", same, ["--now=2024/12/31", "reg", "-Mn", "-X", "$", "--invert", "Assets"]
    zero = lots.replace(b"1 BBB {$2}", b"1 BBB {$0}").replace(b"01/03", b"02/03").replace(b"02/15", b"03/15")
    for plot in ("-j", "-J"):
        yield "lot-invert-plot", zero, [
            "--now=2024/12/31", "reg", "-M", "-X", "$", "--invert", plot, "Assets"]
    alias = b"commodity $\n    alias USD\n" + lots.replace(b"BBB {", b"AAA {")
    yield "lot-invert-alias", alias, ["--now=2024/12/31", "reg", "-M", "-X", "USD", "--invert", "Assets"]

    # The first lot remains part of the position even if both its cost
    # and its first quote are invisible. A later lot is a scalar amount
    # but cannot supply a second cost fallback for the running balance.
    initial = b"""2024/01/01 Buy
    Assets:A    1 AAA {$0}
    Equity

"""
    cash = b"""2024/02/01 Buy
    Assets:A    $1
    Equity

"""
    second = cash.replace(b"$1", b"1 BBB {$2}") + cash.replace(b"02/01", b"04/01").replace(b"$1", b"$3")
    for quote in (b"", b"P 2024/02/15 AAA $0\n", b"P 2024/02/15 AAA $2\n"):
        for row in (cash, cash.replace(b"02/01", b"03/01"), second):
            for flags in ("", "-J", "--revalued-only"):
                yield "lot-invert-hidden", quote + initial + row, [
                    "--now=2024/12/31", "reg", "-M", "-X", "$", "--invert", *flags.split(), "Assets"]
