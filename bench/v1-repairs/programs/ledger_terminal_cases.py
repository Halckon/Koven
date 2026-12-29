"""Deterministic Ledger journals and argv for forecast, inversion and decimal reports."""

from collections.abc import Iterator

Case = tuple[str, bytes, list[str]]
NOW = ["--now", "2024/04/01"]
SCHEDULE = """~ Monthly
    Assets:Broker    1 ABC @ $10.00
    Cash

"""
BUY = """2024/01/01 Buy
    Assets:Broker    3 ABC @ $10.00
    Cash
"""
SALE = """
2024/01/15 Sell
    Assets:Broker    -1 ABC @ $11.00
    Cash
"""
CASH_FIRST = """2024/01/01 Buy
    Cash    $-30.00
    Assets:Broker    3 ABC @ $10.00
"""
MODES = {
    "market": "-V",
    "average": "-V -A",
    "exchange-average": "-X $ -A",
    "deviation": "-V --deviation",
    "gain": "-G",
    "gain-market": "-G -V",
}


def _priced(journal: str, price: str) -> bytes:
    return f"{journal}\nP 2024/02/01 ABC ${price}\n".encode()


def _forecasts() -> Iterator[Case]:
    data = _priced(SCHEDULE + BUY, "11.01")
    trader = ["--account-rewrite", "Broker=Trader"]
    cash = ["--account-rewrite", "Cash=Checking"]
    rules = {
        "trader": trader,
        "plain": [],
        "miss": ["--account-rewrite", "Missing=Unused"],
        "cash": cash,
        "same": ["--account-rewrite", "Broker=Assets:Broker"],
        "payee": ["--payee-rewrite", "Forecast=Expected"],
        "buy": ["--payee-rewrite", "Buy=Trade"],
        "broker-only": [*trader, "Broker"],
        "cash-only": [*trader, "Cash"],
    }
    for day in ("03/01", "04/01", "04/02", "06/01", "07/20"):
        args = ["--unrealized", *NOW, "bal", "-V", "--forecast", f"d<[2024/{day}]"]
        for name, flags in rules.items():
            yield f"forecast-{day.replace('/', '')}-{name}", data, args + flags

    # Only the original postings retain the visited flag for the stopping predicate.
    base = ["bal", *NOW, "-V", "--unrealized", "--forecast"]
    for account in ("Cash", "Broker"):
        for name, rule in (("trader", trader), ("cash", cash)):
            args = [*base, f"account=~/{account}/", *rule]
            yield f"forecast-gate-{account.lower()}-{name}", data, args

    # Plans can reach their first rejected occurrence on different days.
    for plan, start in (("aligned", ""), ("offset", " from 2024/04/15")):
        other = f"~ Monthly{start}\n    Assets:Broker    2 ABC @ $10.00\n    Cash\n\n".encode()
        for day in ("03/01", "05/14", "05/16"):
            key = f"forecast-{plan}-{day.replace('/', '')}"
            args = [*base, f"d<[2024/{day}]"]
            yield key, other + data, args
            yield key + "-trader", other + data, args + trader

    for name, flags in (("exchange", "-X $ --unrealized"), ("market", "-V"),
                        ("units", ""), ("actual", "-V --unrealized --actual")):
        args = ["bal", *NOW, *flags.split(), "--forecast-while", "d<[2024/06/01]"]
        yield f"forecast-while-{name}", data, args
        yield f"forecast-while-{name}-trader", data, args + trader
    directive = b"account-rewrite Broker  Trader\n"
    yield "forecast-directive", directive + data, [*base, "d<[2024/06/01]"]


def _inversions() -> Iterator[Case]:
    base = ["bal", "--unrealized", *NOW]
    journals = {"buy": SCHEDULE + BUY, "sale": BUY + SALE, "cash-first": CASH_FIRST}
    for name, journal in journals.items():
        for price in ("12.00", "9.00"):
            data = _priced(journal, price)
            key = f"invert-{name}-{price.split('.')[0]}"
            for mode, flags in MODES.items():
                args = base + flags.split()
                yield f"{key}-{mode}", data, args
                yield f"{key}-{mode}-after", data, [*args, "--invert"]
                if mode in ("gain", "deviation"):
                    yield f"{key}-{mode}-before", data, [*base, "--invert", *flags.split()]

            # Option order matters when deviation is applied to inverted amounts.
            for order, flags in (("plain", "-V --deviation"), ("after", "-V --deviation --invert"),
                                 ("before", "-V --invert --deviation")):
                for layout in ("--flat", "--collapse", "--depth 1"):
                    label = layout.split()[0].lstrip("-")
                    yield f"{key}-{order}-{label}", data, [*base, *flags.split(), *layout.split()]


def _decimals() -> Iterator[Case]:
    # Keep the command after the global options here, including for shared modes.
    reports = {mode: "bal " + flags for mode, flags in MODES.items()}
    reports.update({
        "future": "bal -V --forecast d<[2024/07/01]",
        "budget-balance": "bal -V --budget",
        "budget": "budget -V",
        "past": "bal -V --forecast d<[2024/03/01]",
    })
    for plan, prefix in (("monthly", SCHEDULE), ("actual", "")):
        for name, entries in (("buy", BUY), ("sale", BUY + SALE)):
            for price in ("12.00", "9.00"):
                data = _priced(prefix + entries, price)
                key = f"decimal-{plan}-{name}-{price.split('.')[0]}"
                for report, command in reports.items():
                    yield f"{key}-{report}", data, ["--unrealized", *NOW, *command.split()]


def _amounts() -> Iterator[Case]:
    # Sell below the final quote, above the purchase cost. An identity
    # expression uses cost while a computed amount carries only open units.
    trade = BUY + """
2024/01/15 Sell
    Assets:Broker    -1 ABC {$10.00} @ $11.00
    Cash              $11.00
    Income:Realized
"""
    data = _priced(trade, "13.00")
    fixed = _priced(trade.replace("3 ABC @", "3 ABC {=$10.00} @"), "13.00")
    expose = 'commodity == "ABC" ? amount : 0'
    for mode in ("-V", "-X $"):
        prefix = "amount-" + mode[1]
        args = ["bal", *mode.split(), "--unrealized", *NOW]
        for name, expr in {
            "identity": "amount",
            "computed": "(amount)",
            "priced": "market(amount, value_date, exchange)",
            "scaled": "market(amount * 2, date, exchange)",
            "branch": 'commodity == "ABC" ? market(a, date, exchange) : 0',
            "filter": expose,
            "other": 'commodity != "ABC" ? 0 : amount',
            "missing": 'commodity == "ZZZ" ? amount : 0',
            "double": 'commodity(amount) == "ABC" ? amount * 2 : 0',
            "scalar": "quantity(amount)",
        }.items():
            yield f"{prefix}-{name}", data, [*args, "-t", expr]
        # Only the bare identity preserves the default market report.
        for option in ("--invert", "--average", "--deviation"):
            yield f"{prefix}-identity-{option[2:]}", data, [*args, "-t", "amount", option]
        # Grouping keeps the units unchanged. Average and deviation
        # still use the computed total in either position on the CLI.
        for option in ("--average", "--deviation"):
            for flag in ("-t", "--amount"):
                key = f"{prefix}-computed-{option[2:]}-{flag.lstrip('-')}"
                yield f"{key}-first", data, [*args, flag, "(amount)", option]
                yield f"{key}-last", data, [*args, option, flag, "(amount)"]
        yield f"{prefix}-long", data, [*args, "--amount", expose]
        yield f"{prefix}-invert", data, [*args, "--invert", "-t", expose]
        yield f"{prefix}-no-change", data, [*args, "--no-revalued", "-t", expose]
        yield f"{prefix}-loss", _priced(trade, "9.00"), [*args, "--unrealized-losses", "Loss", "-t", expose]
        yield f"{prefix}-fixed", fixed, [*args, "-t", "amount * 2"]
        yield f"{prefix}-zero", fixed, [*args, "-t", "amount * 0"]
    yield "amount-register", data, ["reg", "Broker", "-t", "amount * 2"]


def cases() -> Iterator[Case]:
    """Yield stable IDs, stdin bytes and report arguments after the shared -f - prefix."""
    yield from _forecasts()
    yield from _inversions()
    yield from _decimals()
    yield from _amounts()
