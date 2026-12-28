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
