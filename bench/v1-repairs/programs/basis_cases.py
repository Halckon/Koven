"""Open balances for periodic -B -X are denominated in settlement currencies."""


def cases():
    rates = b"""P 2024/01/01 EUR $1
P 2024/06/01 EUR $3

"""
    free = b"""2024/02/01 Opening
    Cash:Free    10 EUR
    Equity

"""
    paid = b"""2024/02/02 Purchase
    Cash:Paid    5 EUR @ $1
    Equity

"""
    more = b"""2024/03/01 Deposit
    Cash:Free    $20
    Equity

2024/06/01 Closing
    Cash:Free    10 EUR
    Equity
"""
    fixed = free.replace(b"10 EUR", b"5 ABC {=2 EUR}")
    trade = free.replace(b"10 EUR", b"5 ABC @ 2 EUR")
    for name, entries in (("free", free), ("paid", paid), ("mixed", free + paid),
                          ("fixed", fixed), ("trade", trade)):
        for mode in ("-Mn", "-M", ""):
            yield "basis-" + name, rates + entries + more, [
                "--now=2024/12/01", "reg", "Cash", "-B", "-X", "$", *mode.split()]
    # Later journal lines can belong to an earlier period. Both opening
    # balances must already be present when the June quote is applied.
    for mode in ("-Mn", "-M"):
        yield "basis-repeated", rates + (free + more + b"\n") * 2, [
            "--now=2024/12/01", "reg", "Cash", "-B", "-X", "$", mode]
