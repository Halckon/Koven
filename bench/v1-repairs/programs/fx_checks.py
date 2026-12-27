"""Check posting settlement, price history and per-lot currency against Ledger."""
import hashlib
from itertools import product
import json
from pathlib import Path
import subprocess
import sys


def invoke(app, data, cmd):
    p = subprocess.run([app, '--args-only', '--columns=80', '-f', '-', *cmd.split()],
                       input=data.encode(), capture_output=True, timeout=5)
    return [p.returncode, p.stdout.decode(), p.stderr.decode()]


rows = []


def check(data, cmd, **fields):
    a, b = [invoke(exe, data, cmd) for exe in ('upstream/bin/ledger', sys.argv[1])]
    if a[0] or a[2] or not a[1]:
        raise ValueError((fields, cmd, a))
    rows.append(dict(**fields, cmd=cmd, match=a == b,
                     input=hashlib.sha256(data.encode()).hexdigest(), reference=a, candidate=b))


# Virtual costs settle without publishing a quote. A later explicit price
# must still value the holding. A real trade publishes its price immediately.
for cost, price, cmd in product(
        ('(@) $7', '(@@) $21', '@ $7', '@@ $21'), ('', 'P 2022/02/01 DEF $9'),
        ('bal', 'bal -V --unrealized', 'bal -B -X CHF --unrealized', 'bal -X CHF --unrealized', 'prices')):
    data = f"""P 2022/01/01 $ CHF0.80
P 2022/02/01 $ CHF0.60

2022/01/10 Trade
    Assets:Stocks    3 DEF {cost}
    Assets:Bank

{price}
"""
    check(data, cmd, cost=cost, price=price)

# A lot keeps its annotation currency under -V. Proceeds in another
# primary currency are comparable under -X, not automatically under -V.
for sale, quote, cmd in product(
        ('@ $17.00', '@@ $34.00'), ('', 'P 2022/02/20 DEF 12.00 CHF'),
        ('bal -V --unrealized', 'bal -X CHF --unrealized', 'bal -X $ --unrealized')):
    data = f"""P 2022/01/01 CHF $1.10
P 2022/02/01 CHF $1.25

2022/01/01 Currency
    Assets:Foreign    100.00 CHF @ $1.10
    Assets:Bank

2022/01/10 Purchase
    Assets:Stocks    6 DEF @ 10.00 CHF
    Assets:Foreign

2022/02/10 Sale
    Assets:Stocks    -2 DEF {{10.00 CHF}} {sale}
    Assets:Bank    $34.00

{quote}
"""
    check(data, cmd, sale=sale, quote=quote)

for directive, cmd in product(('N DEF', 'commodity DEF\n    nomarket'),
                              ('bal -V --unrealized', 'bal -X $ --unrealized')):
    data = f"""{directive}

2022/01/10 Purchase
    Assets:Stocks    6 DEF @ $10
    Assets:Bank

P 2022/02/10 DEF $15
"""
    check(data, cmd, directive=directive)

# Negative quantities, lot annotations and settlement style must survive
# a virtual sale, including a price different from its basis.
for cost, cmd in product(('(@) 1.30 USD', '(@@) 13.00 USD'), ('bal', 'bal -B', 'bal -X CHF --unrealized')):
    data = f"""2022/01/10 Sale
    Assets:Shares    -10.00 CHF {{1.23 USD}} {cost}
    Assets:Bank
"""
    check(data, cmd, cost=cost)

for target in ('$,CHF', '$!,CHF', 'CHF:$', 'XYZ:$,CHF', 'CHF:$,GBP:$'):
    data = """P 2022/01/01 CHF $2
P 2022/01/01 GBP $3

2022/01/05 Trade
    Assets:A    4 CHF
    Assets:B    6 GBP
    Equity
"""
    check(data, 'bal Assets -X ' + target)

# Only the selected route needs arithmetic. A large unused leg must not
# overflow a perfectly representable conversion through a fresher quote.
check("""P 2022/01/01 DEF 9000000000 XYZ
P 2022/01/02 DEF $2

2022/01/05 Trade
    Assets:A    4 DEF
    Equity
""", "bal -X $")

# A posting without a commodity cannot imply an inverse currency quote.
for cmd in ('prices', 'bal -V --unrealized'):
    check("""2022/01/04 Transfer
    Assets:A    300 DKK
    Assets:B    -1000 @ 0.3 DKK

2022/01/06 Purchase
    Assets:C    5 DEF @ $12
    Assets:B

P 2022/02/10 DEF $13
""", cmd)

# A longer path wins only if its oldest visible rate is fresher.
for day in ('2022/01/15', '2022/02/15', '2022/03/15', '2022/04/15'):
    check("""P 2022/01/01 DEF $5
P 2022/02/01 DEF 3 CHF
P 2022/03/01 CHF $2
P 2022/04/01 DEF $7

2022/01/05 Trade
    Assets:A    4 DEF
    Equity
""", "bal -X $ --now " + day)

# A fixed lot overrides the commodity value. An ordinary trade supplies a
# settlement price but must not mask an explicit commodity value.
for trade, cmd in product(('@ $3', '(@) $3', '{=$3} @ $3', '{=$3}', '{=$3} (@) $3'),
                          ('bal -V', 'bal -V --unrealized', 'bal -X $')):
    check(f"""commodity DEF
    value $7

2024/01/01 Trade
    Assets:Stock    2 DEF {trade}
    Assets:Cash
""", cmd, trade=trade)

# Round individual costs to the known commodity scale, not the scale of
# a unit quote or the unrounded product.
for prelude, posting in (('commodity $\n    format $1,000.00\n', '3.01 DEF @ $0.33'),
                         ('P 2024/02/01 DEF $7.00\n', '3.01 DEF @ $0.33'),
                         ('2023/01/01 Currency\n    Before    100.00 CHF\n    Cash\n\n',
                          '3 DEF @ 3.123 CHF')):
    for cmd in ('bal -B', 'bal -B --unrealized'):
        check(prelude + f"""2024/01/01 Trade
    Assets:Stock    {posting}
    Assets:Cash
""", cmd, posting=posting)

# A fixed lot or commodity price only applies to components the -X
# selector actually requests. Include both forced and source-limited goals.
for trade, target in product(('{=$3}', '@ $3'),
                             ('DEF', 'DEF,$', 'GBP:DEF', 'GBP:$', 'DEF:DEF', '$!,DEF', 'DEF:CHF', 'CHF')):
    check(f"""commodity DEF
    value $7

2024/01/01 Trade
    Assets:Stock    2 DEF {trade}
    Assets:Cash
""", 'bal -X ' + target, trade=trade)

# A same-currency match ends the search. An ineligible, unforced
# destination does not consume the next forced or source-specific rule.
for target in ('DEF!,$!', 'DEF:DEF,DEF:$', '$!,DEF!', 'DEF,$!'):
    check("""P 2024/01/01 DEF $3

2024/01/01 Trade
    Assets:Stock    2 DEF
    Assets:Cash
""", 'bal -X ' + target)

# A fixed lot is a local annotation, not an inferred market quote for
# the cash counterposting, even in the presence of an explicit trade.
for lot, goal in product(('{=$3}', '{{=$6}}'), ('DEF', 'CHF!', 'DEF:DEF,DEF:$', 'CHF!,DEF')):
    check(f"""2024/01/01 Trade
    Assets:Stock    2 DEF {lot} @ $3
    Assets:Cash
""", 'bal -X ' + goal, lot=lot)

Path(sys.argv[2]).write_text(json.dumps(rows, indent=2))
print('fx', sum(r['match'] for r in rows), len(rows))
sys.exit(int(not all(r['match'] for r in rows)))
