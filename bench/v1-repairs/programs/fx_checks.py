"""Check posting settlement, price history and per-lot currency against Ledger."""
import hashlib
from itertools import permutations, product
import json
from pathlib import Path
import subprocess
import sys


def invoke(app, data, cmd):
    p = subprocess.run([app, '--args-only', '--columns=80', '-f', '-', *cmd.split()],
                       input=data.encode(), capture_output=True, timeout=5)
    return [p.returncode, p.stdout.decode(), p.stderr.decode()]


rows = []


def check(data, cmd, *, empty=False, **fields):
    a, b = [invoke(exe, data, cmd) for exe in ('upstream/bin/ledger', sys.argv[1])]
    if a[0] or a[2] or bool(a[1]) == empty:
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

# Fixed lots retain their value across both price changes. In a mixed
# register only the floating lot moves, even when the two quantities net
# to zero and the only distinction between the lots is the '=' marker.
quotes = """P 2024/01/02 DEF $5
P 2024/01/03 DEF $7
"""
trade = """2024/01/01 Trade
    Assets:Stock    {units} DEF {lot}
    Assets:Cash

"""
for lot, units in product(('{=$3} @ $3', '{{=$6}} @@ $6'), (2, -2)):
    fixed = trade.format(units=units, lot=lot)
    mixed = fixed + """2024/01/01 Buy
    Assets:Other    2 DEF {$3} @ $3
    Assets:Cash

""" + quotes
    for cmd in ('reg -V', 'reg Stock -X $', 'reg Stock -X DEF'):
        check(fixed + quotes, cmd, lot=lot, units=units)
    for cmd in ('reg -V', 'reg Stock -V', 'reg Other -V', 'reg -V --end 2024/01/03',
                'reg -V --no-revalued', 'reg -X DEF:$', 'reg -X $!,DEF'):
        check(mixed, cmd, lot=lot, units=units)

# -V leaves primary and non-market commodities alone. -X may explicitly
# request them, but exchanging into an alias of the holding is an identity.
for directive, target in (('N DEF', '$'), ('P 2023/12/01 ABC 4 DEF', '$'),
                          ('commodity DEF\n    alias GBP', 'GBP')):
    for cmd in ('reg Stock -V', 'reg Stock -X ' + target):
        check(directive + '\n' + trade.format(units=2, lot='{=$3} @ $3') + quotes, cmd, directive=directive)

# An annotation after the trade marker belongs to the settlement, not
# the holding. DEF must still follow the next market quote.
for lot in ('@ $3 {=$3}', '@@ $6 {{=$6}}', '(@) $3 {=$3}', '(@@) $6 {{=$6}}'):
    check("P 2023/12/01 DEF $3\n" + trade.format(units=2, lot=lot) + quotes, 'reg Stock -V', lot=lot)

# A CHF settlement annotation must not override the holding's USD quote.
check("P 2023/12/01 DEF $9\n" + trade.format(units=2, lot='(@) $3 {=2 CHF}'), 'reg Stock -V', lot='(@) $3 {=2 CHF}')

# An explicit single target may use the lot price before the first
# market quote. Settlement annotations do not set the holding's price.
for trade, quote, cmd in product(
        ('(@) $3 {=$4}', '(@@) $6 {{=$6}}', '{$2} (@) $3', '(@) $3'),
        ('', 'P 2023/12/01 DEF $9\n'),
        ('reg Stock -X $', 'bal Stock -X $', 'reg Stock -X CHF', 'reg Stock -X DEF:$')):
    check(quote + f"""2024/01/01 Trade
    Assets:Stock    2 DEF {trade}
    Assets:Cash
""", cmd, trade=trade, quote=quote)

# Without -H, a balance can only fall back to a lot on a single
# amount. Additional postings also affect parent and grand totals.
for second, account, cmd in product(
        ('-2 DEF (@) $4', '1 DEF (@) $4', '1 DEF (@) $3', '1 XYZ (@) $3'),
        ('Stock', 'Other'), ('bal -X $', 'bal Stock -X $ --empty', 'bal -H -X $', 'bal --flat -X $', 'reg Stock -H -X $')):
    check(f"""2024/01/01 Buy
    Assets:Stock    2 DEF (@) $3
    Assets:Cash

2024/01/02 Trade
    Assets:{account}    {second}
    Assets:Cash
""", cmd, second=second, account=account)

# Expressions see raw quantities, while display fields use the matching
# price of a single lot. Filtering on the raw value must see two, not six.
for field in ('total', 'amount', 'display_total', 'display_amount', 'T', 't'):
    data = """2024/01/01 Trade
    Assets:Stock    2 DEF (@) $3
    Assets:Cash
"""
    check(data, f'bal Stock -X $ --format %(quantity({field}))')
    check(data, f'bal Stock -X $ --display quantity({field})>3', empty=field in ('total', 'amount'))

# The two units in A have a higher display value than the three in B.
for field, wrapper in product(('total', 'amount', 'display_total', 'display_amount'),
                              ('{}', 'quantity({})', '-quantity({})', 'abs(quantity({}))')):
    check("""2024/01/01 Buy
    Assets:A    2 DEF (@) $3
    Assets:Cash

2024/01/02 Buy
    Assets:B    3 DEF (@) $1
    Assets:Cash
""", 'bal Assets:[AB] --flat -X $ --no-total --format %(account) --sort ' + wrapper.format(field))

# A lot fallback only affects the displayed amount. Both unpriced
# raw keys tie, whether or not one holding has a lot annotation.
for key in ('total', '-total,-account', 'amount', '-amount,-account'):
    check("""2024/01/01 Trade
    Assets:A    3 DEF
    Assets:Cash

2024/01/02 Trade
    Assets:B    3 DEF (@) $1
    Assets:Cash
""", 'bal Assets:[AB] --flat -X $ --no-total --format %(account) --sort ' + key)

# A virtual trade can supply a posting's display amount before the first
# quote. Combining postings removes the price from the running balance.
def journal(*items):
    return ''.join(f"""2024/01/{i:02d} Trade
    Assets:Stock    {item}
    Assets:Cash

""" for i, item in enumerate(items, 1))


for second in ('1 DEF (@) $3', '1 DEF (@) $4', '-2 DEF (@) $4', '1 DEF',
               '1 XYZ (@) $3', '1 DEF (@) 4 CHF', '1 DEF {=$4} (@) $4',
               '1 DEF (@@) $3', '1 DEF {$3} (@) $4'):
    data = journal('2 DEF (@) $3', second)
    for cmd in ('reg Stock -X $', 'reg Stock -H -X $', 'reg Stock -X $ --tail 1',
                'reg Stock -X $ --no-rounding', r'reg Stock -X $ --format %A=%t/%T\n'):
        check(data, cmd, second=second)
    check('P 2023/12/01 DEF $9\n' + data, 'reg Stock -X $', second=second, prior_quote=True)

for items in (('2 DEF (@) $3',), ('1 DEF',), ('2 DEF (@) $3', '1 DEF (@) $4'),
              ('1 DEF', '2 DEF (@) $3'), ('2 DEF (@) $3', '-2 DEF (@) $4', '1 DEF (@) $5')):
    for quote in ('', 'P 2024/01/04 DEF $6\nP 2024/01/05 DEF $8\n'):
        check(journal(*items) + quote, 'reg Stock -X $', items=items, quote=quote)

for cmd in ('reg -X $', 'reg Stock -X $ --head 1', 'reg Stock -X $ --amount-width 18 --total-width 13'):
    check(journal('2 DEF (@) $3', '1 XYZ (@) $4'), cmd)


# An aggregate of identical lots keeps the lot price until it meets
# another lot. An implicit trade date also contributes to lot identity.
for second in ('2 DEF {$3}', '2 DEF {$3.00}', '2 DEF {$3} (@) $4',
               '2 DEF {$3} [2023/04/02]', '2 DEF {$4}'):
    for end in ('', 'P 2024/01/04 DEF $4\n'):
        check(journal('1 DEF {$3}', second) + end, 'reg Stock -X $', second=second, end=end)
check(journal('1 DEF {$3}', '2 DEF {$3}', '1 DEF {$4}') + 'P 2024/01/04 DEF $4\n', 'reg Stock -X $')
check(journal('1 DEF (@) $3', '2 DEF (@) $3').replace('01/02', '01/01'), 'reg Stock -X $')
for condition in ('false', 'false --tail 1', 'date<[2024/01/02]', 'date>=[2024/01/02]'):
    check(journal('2 DEF (@) $3', '1 DEF (@) $4'), 'reg Stock -X $ --display ' + condition,
          empty=condition.startswith('false'))

# The lot's precision is independent of the market's display scale.
for price, quote in product(('2.5', '3.9', '3.5', '4.5', '4.6', '5.5'), ('4', '5')):
    check(journal('1 DEF {$' + price + '}') + f'P 2024/01/04 DEF ${quote}\n',
          'reg Stock -X $', price=price, quote=quote)
for quote in ('4', '4.0', '4.00'):
    check(journal('1 DEF {$3.50}', '2 DEF {$3.5}') + f'P 2024/01/04 DEF ${quote}\n',
          'reg Stock -X $', quote=quote)

# Each column's continuation starts at its own offset. The first line keeps
# the fixed 14-character field even with custom report or total widths.
multi = """2024/01/01 First
    Assets:Cash    25 GBP
    Equity

2024/01/02 Second
    Assets:Cash    12 EUR
    Equity

2024/01/03 Third
    Assets:Cash    -3 CHF
    Assets:Other
"""
for option in ('', '--flat', '--no-total', '--columns=60', '--columns=120',
               '--total-width=18', '--prepend-width=3', '--force-color'):
    check(multi, 'bal --dc ' + option)

# An explicit scalar is column zero, even when negative. A bare identifier
# before --dc is replaced by its pair. Inversion never swaps the columns.
deposit = """2024/01/01 Deposit
    Assets:Cash    $12
    Equity
"""
for expr in ('abs(amount)', 'amount', '-amount', 'quantity(amount)'):
    for options in (('--dc', '--amount ' + expr), ('--dc', '--amount ' + expr, '--invert')):
        for order in permutations(options):
            check(deposit, 'bal ' + ' '.join(order))

for order in ('--dc --invert', '--invert --dc'):
    check(deposit, 'bal ' + order)

# Revalue each side independently, including losses, short positions and a
# full sale that has zero net units but nonzero debit and credit adjustments.
for units, price, mode in product((3, -3), (8, 14), ('-V', '-X $')):
    data = f"""2024/01/10 Trade
    Assets:Shares    {units} ABC @ $10
    Assets:Bank

P 2024/02/01 ABC ${price}
"""
    for order in ('--dc --invert', '--invert --dc'):
        check(data, 'bal --unrealized ' + mode + ' ' + order)
    # Revaluing a scalar must compare its transformed cost and market
    # amount. In particular the number of shares is not a cash value.
    for expr in ('abs(amount)', '-amount', 'amount*2', 'quantity(amount)'):
        check(data, 'bal --unrealized ' + mode + ' --dc --amount ' + expr)
    check(data, 'bal --unrealized ' + mode + ' --amount abs(amount) --invert --dc')
    for other in ('', multi + '\n'):
        check(other + data, 'bal --dc --unrealized ' + mode)

for mode in ('-V', '-X $'):
    check("""2024/01/01 Buy
    Assets:Broker    3 ABC @ $10
    Assets:Broker    $-30

2024/02/01 Sell
    Assets:Broker    -3 ABC {$10} @ $14
    Income:Gain    $-12
    Assets:Broker    $42
""", 'bal --dc --unrealized ' + mode)

check("""2024/01/01 Swap
    Assets:Swap    3 ABC
    Assets:Swap    -6 DEF
""", 'bal --dc -X ABC Assets:Swap')

check("""2024/01/01 Trade
    Assets:Stock    2 ABC @ 0.2 XYZ
    Assets:Bank

2024/01/02 Deposit
    Assets:Bank    3 XYZ
    Equity
""", 'bal --dc --flat')

for cmd in ('bal --dc -B', 'bal -B --dc'):
    check("""2024/01/01 Buy
    Assets:Shares    3 ABC @ $10
    Assets:Bank
""", cmd)


# A two-commodity swap with one unpaired lot publishes its balancing
# rate and the lot quote. Reversing the postings keeps the same source.
for lot, reverse in product(('{3 CHF}', '{{30 CHF}}'), (False, True)):
    legs = ['10 ABC ' + lot, '-20 DEF']
    if reverse:
        legs.reverse()
    data = f"""2024/02/01 Swap
    Assets:Stock    {legs[0]}
    Assets:Other    {legs[1]}
"""
    for cmd in ('prices', 'reg -X CHF'):
        check(data, cmd, lot=lot, reverse=reverse)

# A transfer, a fixed lot and virtual costs publish no rate. A real
# explicit sale publishes the execution rate alone, never its lot basis.
for lot, other, empty in (
        ('{3 CHF}', '', True), ('{3 CHF}', '-10 ABC {3 CHF}', True),
        ('{=3 CHF}', '-30 CHF', True), ('{3 CHF} (@) 2 DEF', '-20 DEF', True),
        ('{3 CHF} (@@) 20 DEF', '-20 DEF', True), ('{3 CHF} @ 2 DEF', '-20 DEF', False),
        ('{3 CHF} @@ 20 DEF', '-20 DEF', False)):
    data = f"""2024/02/01 Move
    Assets:Stock    10 ABC {lot}
    Assets:Other    {other}
"""
    check(data, 'prices', lot=lot, other=other, empty=empty)

# Keep each pair's quote history together. If ABC is already a quote
# currency, the other posting is the source and ABC has no CHF quote.
data = """2024/02/01 First
    Assets:Stock    10 ABC {3 CHF}
    Assets:Other    -20 DEF

2024/02/02 Second
    Assets:Stock    10 ABC {{40 CHF}}
    Assets:Other    -50 DEF
"""
check(data, 'prices')
check('P 2024/01/01 X 2 ABC\n' + data, 'prices ABC', empty=True)

# A one-post collapse retains the posting's amount for show/only.
for acct, predicate, section in product(('Stock', 'Other'), ('amount>0', 'amount<0', 'amount'), ('show', 'only')):
    hidden = (acct, predicate) in (('Stock', 'amount<0'), ('Other', 'amount>0'))
    check("""2024/01/01 Cash
    Assets:Stock    10 USD
    Assets:Other    -10 USD
""", f'reg --dc --collapse {acct} {section} expr {predicate}', empty=hidden)


# The default CSV quantity preserves the unrounded converted number,
# including a per-lot price with more digits than the commodity display.
for basis, prefix in ((' {3.15 CHF}', ''), (' {3.125 CHF}', ''),
                      ('', 'P 2023/12/31 ABC 3.1254 CHF\n')):
    for cmd in ('csv -X CHF Stock', 'csv --dc -X CHF', 'csv --dc -X CHF --no-rounding'):
        check(prefix + f"""2024/01/01 Cash
    Assets:Stock    10 ABC{basis}
    Assets:Other    -20 DEF
""", cmd, basis=basis, prefix=prefix)


# Inversion changes the net total, not the side of a posting.
for flags, acct in product(('--dc --collapse --invert', '--invert --dc --collapse'), ('Stock', 'Other', '')):
    check("""2024/01/01 Cash
    Assets:Stock    10 USD
    Assets:Other    -10 USD
""", f'reg {flags} {acct}')
check("""2024/01/01 Cash
    Assets:Stock    10 USD
    Assets:Stock    -3 USD
    Assets:Other    -7 USD
""", 'reg --dc --collapse Stock --invert')

# Each [] group settles independently of real and informational postings.
# Compare quantities so display rounding cannot hide fractional lot gains.
check("""2025/01/01 Trade
    [Stock]  1 GAL {$2} @@ $3
    [Offset]
""", r'reg --no-rounding --format %(account)=%(quantity(amount))\n Offset')
check("""2025/01/01 Separate groups
    Assets:Stock  10 GAL {$2.00} @@ $25.30
    [Budget:Stock]  11 GAL {$2.10} @@ $25.37
    Assets:Offset
    [Budget:Offset]
""", r'reg --no-rounding --format %(account)=%(quantity(amount))\n Offset')
check("""2025/01/01 Sub-unit swap
    Assets:Coins  -10 BTC {100 EUR} @ 2 ETH {50.02 EUR}
    [Budget:Coins]  -10 BTC {100 EUR} @ 2 ETH {49.97 EUR}
    Assets:Coins  20 ETH {50.02 EUR}
    [Budget:Coins]  20 ETH {49.97 EUR}
    Assets:Offset
    [Budget:Offset]
""", r'reg --no-rounding --format %(account)=%(quantity(amount))\n Offset')
check("""2025/01/01 Total lot
    [Fund]  -101 FOO {{$250.50}} @@ $500
    [Cash]  $500
    [Offset]
""", r'reg --no-rounding --format %(account)=%(quantity(amount))\n Offset')
check("""2025/01/01 Sale
    [Fund]  -3 FOO {$2.50} @ $4
    [Offset]
    (Memo)  $99
""", r'reg --no-rounding --format %(account)=%(quantity(amount))\n Offset')
check("""2025/01/01 Purchase
    [Offset]
    [Fund]  3 FOO {$2} @ $4
    [Fees]  $1
""", r'reg --no-rounding --format %(account)=%(quantity(amount))\n Offset')
check("""2025/01/01 No lot
    [Fund]  2 FOO @ $3
    [Offset]
""", r'reg --no-rounding --format %(account)=%(quantity(amount))\n Offset')
check("""2025/01/01 Explicit offset
    [Fund]  2 FOO {$3} @ $4
    [Offset]  $-6
""", r'reg --no-rounding --format %(account)=%(quantity(amount))\n Offset')
check("""2025/01/01 Real only
    Fund  2 FOO {$3} @ $4
    Offset
""", r'reg --no-rounding --format %(account)=%(quantity(amount))\n Offset')

# Check currency and quantity. The suffix after @ annotates settlement,
# never the original holding. An unpaired swap has two offset components.
for item in ('0.1 FOO @ $20 {$19}', '0.1 FOO @ 14 EUR {13 EUR}', '3 FOO @ 4 EUR {$2}',
             '3 FOO (@) 4 EUR {$2}', '1 GAL {$2}', '1 GAL {=$2}', '1 GAL {$2} @ 3 CHF',
             '-10 BTC {100 EUR} @ 2 ETH {49.97 EUR}', '10 BTC {100 EUR} @ 2 ETH {49.97 EUR}',
             '-10 BTC {100 EUR} @ 2 ETH {50 EUR}', '-10 BTC {100 EUR} @ 2 ETH {51 EUR}',
             '-10 BTC {100 EUR} @@ 20 ETH {49.97 EUR}', '-10 BTC {100 EUR} @ 2 ETH {51 USD}'):
    check(f"""2025/01/01 Test
    [Stock]  {item}
    [Offset]
""", r'reg --no-rounding --format %(account)=%(quantity(amount))-%(commodity(amount))\n Offset', item=item)
for units in (5, 20):
    check(f"""2025/01/01 Swap
    [Stock]  -10 BTC {{100 EUR}} @ 2 ETH {{49.97 EUR}}
    [Wallet]  {units} ETH {{49.97 EUR}}
    [Offset]
""", r'reg --no-rounding --format %(account)=%(quantity(amount))-%(commodity(amount))\n Offset', units=units)


# Counterpart lots with different prices remain separate, ordered by
# commodity, then by numeric price. A total on the trade has its own scale.
for leg in ('10 ETH {5 EUR}', '20 ETH {51 EUR}', '20 ETH', '5 ABC', '5 XAU'):
    check(f"""2025/01/01 Swap
    [Stock]  -10 BTC {{100 EUR}} @ 2 ETH {{49.97 EUR}}
    [Other]  {leg}
    [Offset]
""", r'reg --no-rounding --format %(account)=%(quantity(amount))-%(commodity(amount))\n Offset', leg=leg)
for item in ('-10 BTC {100 EUR} @@ 20 ETH {{999.4 EUR}}',
             '-10 BTC {100 EUR} @ 2 ETH {{999.4 EUR}}',
             '-10 BTC {100 EUR} @@ 20 ETH {{=999.4 EUR}}',
             '1 GAL {$2} @ $3 {5 EUR}', '1 GAL {$2} @ $3 {$2}', '-1 GAL {$2} @@ $3 {$2}'):
    check(f"""2025/01/01 Swap
    [Stock]  {item}
    [Offset]
""", r'reg --no-rounding --format %(account)=%(quantity(amount))-%(commodity(amount))\n Offset', item=item)


# Diagnostic layouts differ, so check acceptance separately from exact output.
for kind, other in product(('{$2}', '{=$2}'), ('', ' {$2}', ' {=$2}', ' {$3}')):
    data = f"""2025/01/01 Sale
    [Stock]  3 FOO @ 4 EUR {kind}
    [Offset]  -12 EUR{other}
"""
    cmd = 'reg Offset'
    ref, result = [invoke(exe, data, cmd) for exe in ('upstream/bin/ledger', sys.argv[1])]
    if other == ' ' + kind:
        if ref != result or ref[0] or not ref[1] or ref[2]:
            raise ValueError(('matching virtual lot', kind, other, ref, result))
    else:
        for status, stdout, stderr in (ref, result):
            if status != 1 or stdout or 'Transaction does not balance' not in stderr or '\0' in stderr:
                raise ValueError(('unbalanced virtual lot', kind, other, ref, result))
print('virtual lot acceptance and rejection checks', 8)

# Hidden postings still contribute to the balance, display predicate and
# transaction window. Neither a user account nor a payee identifies a quote.
quotes = """P 2024/01/01 ABC $10.00
P 2024/02/01 ABC $12.00
P 2024/03/01 ABC $11.00

2024/01/01 Commodities revalued
    Assets:Broker  2 ABC @ $10.00
    Cash
"""
for cmd, empty in (
        ('reg -V --revalued-only', False),
        ('reg --revalued-only -X $ Assets:Broker', False),
        ('reg -V --revalued-only Assets:Broker --display total>22', False),
        ('reg -V --revalued-only --display amount<0', False),
        ('reg -V --revalued-only --display amount>10', True),
        ('reg -V --revalued-only --head 1', True),
        ('reg -V --revalued-only --head 2', False),
        ('reg -V --revalued-only --tail 1', False),
        ('reg -V --revalued-only --now 2024/01/10', True),
        ('reg -V --revalued-only --no-revalued', False),
        ('reg --no-revalued --revalued-only -V', False),
        ('reg --revalued-only', False),
        ('reg --revalued-only --revalued', True),
        ('reg --revalued-only -B', True),
        ('reg --revalued-only -H', True),
        ('reg --revalued-only -I', False),
        ('reg --revalued-only -G', False),
        ('reg -V --revalued-only -O', False),
        ('reg -O --revalued-only -V', False),
        ('reg --revalued-only -X $ -O', False),
        ('reg --revalued-only -B -O', False),
        ('reg -V', False)):
    check(quotes, cmd, empty=empty)
check(quotes.replace('Assets:Broker', '<Revalued>'),
      r'reg -V --revalued-only -F %(account)=%(amount)=%(total)\n Revalued')

# Keep the synthetic rows, even when ordinary transaction rows would be grouped.
for option in ('--collapse', '--subtotal', '--by-payee', '-M', '--dow', '--collapse-if-zero'):
    for account in ('', ' Assets:Broker'):
        check(quotes, 'reg -V --revalued-only ' + option + account)
for group in ('account', 'payee'):
    for flags in ('', ' --no-titles', ' Assets:Broker', ' --now 2024/01/10'):
        check(quotes, 'reg -V --revalued-only --group-by '+group+flags, empty='--now' in flags)

# A zero cost is still a priced lot. Keep an unannotated holding as a control.
for lot in ('1 DEF {$0}', '1 DEF {$0.00}', '1 DEF (@) $0', '-1 DEF {$0}', '1 DEF'):
    for flags in ('', ' --empty', ' -j', ' -J', ' --revalued-only'):
        check(journal(lot) + 'P 2024/01/04 DEF $4\n',
              'reg Stock -X $ --now 2024/01/04' + flags, lot=lot)
check(journal('1 DEF {$0}'), 'reg Stock -X $', empty=True)
for second in ('1 DEF {$0}', '1 DEF', '2 DEF {$3}'):
    check(journal('1 DEF {$0}', second) + 'P 2024/01/04 DEF $4\n',
          'reg Stock -X $ --now 2024/01/04', second=second)

# Plotting includes the adjustment as one point. Mixed amounts have
# no single quantity, even when the next total becomes a single unit.
for second in ('1 DEF (@) $4', '-2 DEF (@) $4', '1 DEF'):
    for plot in ('-j', '-J'):
        for flags in ('', ' --tail 1', ' --head 1', ' --no-rounding'):
            check(journal('2 DEF (@) $3', second), 'reg Stock -X $ ' + plot + flags, second=second)

for first, second in (('1 DEF {$3}', '1 DEF {$0}'), ('1 DEF {$0}', '1 DEF {$2}'),
                      ('1 DEF {$0}', '1 DEF {$0} [2024/01/01]')):
    for flags in ('', ' --empty'):
        check(journal(first, second) + 'P 2024/01/04 DEF $4\n',
              'reg Stock -X $ --now 2024/01/04' + flags, first=first, second=second)

zero_lot = journal('1 DEF {$0}') + 'P 2024/01/04 DEF $4\n'
check(zero_lot, r'reg Stock -X $ --format %A=%t/%T\n')
check(zero_lot, 'reg Stock -X $ --now 2024/01/03', empty=True)
# The upstream CLI exposes only the short plot flags. The replay CLI
# also accepts the long names and must produce the same numeric series.
for short, alias in (('-j', '--plot-amount'), ('-J', '--plot-total')):
    data = journal('2 DEF (@) $3', '1 DEF (@) $4')
    ref = invoke('upstream/bin/ledger', data, 'reg Stock -X $ ' + short)
    actual = invoke(sys.argv[1], data, 'reg Stock -X $ ' + alias)
    if ref != actual or ref[0] or not ref[1] or ref[2]:
        raise ValueError((alias, ref, actual))

# A priced round trip can net to zero without being a zero-cost lot.
for mode in ('', ' -j', ' -J'):
    check(journal('1 DEF {$3}', '-1 DEF {$3}', '1 DEF {$5}'), 'reg Stock -X $' + mode)

# A collapse with a single display match forwards the last component,
# then applies the same filter again. An unfiltered pair retains both legs.
def dc_stock(left, right):
    return f"""2024/01/01 Cash
    Assets:Stock    {left} USD
    Assets:Stock    {right} USD
    Assets:Other    {-left-right} USD
"""


for left, right in ((10, -3), (3, -10), (3, -3), (-3, 10), (10, 3), (-10, -3)):
    for section in ('show', 'only'):
        for predicate in ('amount>0', 'amount<0', 'amount'):
            visible = (predicate == 'amount' or (predicate == 'amount>0' and left < 0 < right)
                       or (predicate == 'amount<0' and right < 0 < left))
            check(dc_stock(left, right), f'reg --dc --collapse Stock {section} expr {predicate}',
                  empty=not visible, left=left, right=right)

# The credit leg used in predicates cannot suppress the displayed debit
# when the register takes its amount from the converted value.
for flags in ('-V', '-X USD'):
    for suffix in ('', ' show expr amount'):
        check(dc_stock(10, -3), 'reg --dc --collapse Stock ' + flags + suffix)

# Date identity is independent of the separator and padding. A different
# acquisition date or an unannotated leg must not clear the settlement lot.
for other in (' [2024/01/02]', ' [2024-01-02]', ' [2024.01.02]', ' [2024/1/2]',
              ' [2024-01-03]', ''):
    data = f"""2025/01/01 Sale
    [Stock]  1 FOO @ 1 EUR {{$2}} [2024/01/02]
    [Offset]  -1 EUR {{$2}}{other}
"""
    if other in (' [2024-01-03]', ''):
        for app in ('upstream/bin/ledger', sys.argv[1]):
            code, stdout, stderr = invoke(app, data, 'reg Offset')
            if code != 1 or stdout or 'Transaction does not balance' not in stderr:
                raise ValueError(('virtual lot date', other, code, stdout, stderr))
    else:
        check(data, 'reg Offset', lot_date=other)

# A month/day uses the report date; a later month resolves to the prior year.
for short, full in (('1/2', '2024-01-02'), ('12/20', '2023-12-20')):
    check(f"""2025/01/01 Sale
    [Stock]  1 FOO @ 1 EUR {{$2}} [{short}]
    [Offset]  -1 EUR {{$2}} [{full}]
""", 'reg --now 2024/02/01 Offset', lot_date=short)

# Multiple matching legs still produce a pair. Non-strict ordering
# is the complement of the opposite strict comparison.
for expr in ('amount>=0', 'amount<=0', '0>=amount', '0<=amount'):
    check(dc_stock(11, 2), 'reg --dc --collapse Stock show expr ' + expr)
for expr in ('amount>0', 'amount<0', '0<amount', '0>amount'):
    check(dc_stock(11, 2), 'reg --dc --collapse Stock show expr ' + expr, empty=True)

# Pass the full expression as one argument without changing invoke's split
# convention for existing commands (including literal format backslashes).
for expr in ('amount > 0', 'amount < 0', 'amount >= 0', 'amount <= 0',
             '0 > amount', '0 < amount', '0 >= amount', '0 <= amount', 'amount == 0', '0 != amount'):
    data = dc_stock(10, -3)
    flags = ['reg', '--dc', '--collapse', 'Stock', 'show', 'expr', expr]
    results = []
    for app in ('upstream/bin/ledger', sys.argv[1]):
        p = subprocess.run([app, '--args-only', '--columns=80', '-f', '-', *flags],
                           input=data.encode(), capture_output=True, timeout=5)
        results.append([p.returncode, p.stdout.decode(), p.stderr.decode()])
    ref, actual = results
    if expr in ('amount == 0', '0 != amount'):
        reason = ('Cannot compare a sequence to an amount' if expr == 'amount == 0'
                  else 'Cannot compare an amount to a sequence')
        for status, stdout, stderr in results:
            if status != 1 or stdout or reason not in stderr:
                raise ValueError(('debit/credit comparison', expr, status, stdout, stderr))
    else:
        if ref[0] or ref[2] or bool(ref[1]) != (expr in ('amount < 0', 'amount <= 0', '0 > amount', '0 >= amount')):
            raise ValueError((flags, ref))
        rows.append(dict(cmd=' '.join(flags), input=hashlib.sha256(data.encode()).hexdigest(),
                         match=ref == actual, reference=ref, candidate=actual))

for expr in ('amount>-5', 'amount>=2', 'amount<5', 'amount<=30'):
    check(dc_stock(10, -3), 'reg --dc --collapse Stock show expr ' + expr,
          empty=expr == 'amount>=2')
# A USD component cannot equal a bare number. With no single match the
# predicate sees the collapsed pair and Ledger rejects scalar equality.
one_stock = """2024/01/01 Cash
    Assets:Stock  10 USD
    Assets:Other  -10 USD
"""
for expr in ('amount==10', 'amount!=10', '10==amount', '10!=amount'):
    cmd = 'reg --dc --collapse Stock show expr ' + expr
    check(dc_stock(10, -3).replace(' USD', ''), cmd, empty='==' in expr)
    for data in (dc_stock(10, -3), one_stock):
        if data == one_stock and '!=' in expr:
            check(data, cmd)
            continue
        reason = ('Cannot compare a sequence to an amount' if expr.startswith('amount')
                  else 'Cannot compare an amount to a sequence')
        for exe in ('upstream/bin/ledger', sys.argv[1]):
            code, out, err = invoke(exe, data, cmd)
            if code != 1 or out or reason not in err:
                raise ValueError(('unit comparison', data, expr, code, out, err))
check(one_stock, 'reg --dc --collapse Stock show expr amount<=5')

# Normalize lot dates before matching an explicit [] settlement. Month/day
# dates look back from --now, including across a leap-year boundary.
for trade_day, offset_day in (
        ('2024/01/02', '2024-1-2'), ('2024/01/02', '2024.01.02'),
        ('2024/01/02', '2024/01-02'), ('2024-01', '2024/01/01'),
        ('2024/02/29', '2024-2-29'), ('2000/02/29', '2000.2.29'),
        ('1/2', '2025-01-02'), ('12/20', '2024/12/20'), ('2/29', '2024/02/29')):
    check(f"""2025/01/01 Sale
    [Stock]  1 FOO @ 1 EUR {{$2}} [{trade_day}]
    [Offset]  -1 EUR {{$2}} [{offset_day}]
""", 'reg --now 2025/01/05 Offset', trade_day=trade_day, offset_day=offset_day)

# A malformed date cannot offset a valid lot or even an identical typo.
# Compare the final reason separately from the host's source excerpt.
invalid_lots = []
for trade_day, bad_day, reason in (
        ('2024/01/02', '1/2/2024', 'Invalid date'),
        ('2024/01/02', '01/02/2024', 'Invalid date'),
        ('2024/01/02', '1.2.2024', 'Invalid date'),
        ('2024/01/02', '2024/001/02', 'Invalid date'),
        ('2024/01/01', '2024', 'Invalid date'),
        ('2024', '2024/01/01', 'Invalid date'),
        ('2024/13/02', '2024/13/02', 'Invalid date'),
        ('2024/00/02', '2024/00/02', 'Invalid date'),
        ('2024/01/00', '2024/01/00', 'Day of month value is out of range 1..31'),
        ('1399/01/02', '1399/01/02', 'Year is out of valid range: 1400..9999'),
        ('2024/02/30', '2024/02/30', 'Day of month is not valid for year'),
        ('2023/02/29', '2023/02/29', 'Day of month is not valid for year'),
        ('1900/02/29', '1900/02/29', 'Day of month is not valid for year'),
        ('2024/04/31', '2024/04/31', 'Day of month is not valid for year')):
    data = f"""2025/01/01 Sale
    [Stock]  1 FOO @ 1 EUR {{$2}} [{trade_day}]
    [Offset]  -1 EUR {{$2}} [{bad_day}]
"""
    for app in ('upstream/bin/ledger', sys.argv[1]):
        code, stdout, stderr = invoke(app, data, 'reg --now 2025/01/05 Offset')
        # Ledger reports day zero as an invalid date on Linux and a day
        # range error on macOS. Keep the candidate's range error mandatory.
        error = stderr.rstrip().split('\n')[-1]
        expected = error.startswith('Error: ' + reason)
        if app == 'upstream/bin/ledger' and bad_day == '2024/01/00':
            expected = expected or error == 'Error: Invalid date: 2024/01/00'
        if code != 1 or stdout or not expected:
            invalid_lots.append((app, trade_day, bad_day, code, stdout, stderr))
if invalid_lots:
    raise ValueError(('invalid virtual lot dates', invalid_lots))

# Periods are priced at their inclusive end. Plotting reports the change
# at the next subtotal and at the terminus, while text keeps each quote.
period_prices = """P 2024/01/01 ABC $10.00
P 2024/01/20 ABC $12.00
P 2024/02/03 ABC $13.00
P 2024/02/25 ABC $16.00
P 2024/04/04 ABC $19.00

2024/01/05 Buy
    Assets:Broker  2 ABC @ $10.00
    Cash

2024/02/22 Grocery
    Food  $1
    Cash

2024/03/06 Buy
    Assets:Broker  1 ABC @ $18.00
    Cash
"""
for flags in ('-j', '-J', '', '--revalued-only', '--no-revalued', '-J --no-revalued'):
    check(period_prices, 'reg -M -X $ --now 2024/04/12 Assets ' + flags)
for flags in ('-J -M -V --end 2024/04/12', '-j --period monthly -X $ --now 2024/04/12',
              '-J -X $ --now 2024/04/12'):
    check(period_prices, 'reg Assets ' + flags)

# A transfer creates one transaction per posting. The last selected row
# sets the valuation date of the balance before the final quote.
dated_buy = """P 2024/01/01 $ 0.90 EUR
P 2024/01/10 $ 0.80 EUR

2024/01/01 Buy
    Assets:Brokerage        10 AAPL @ $150  ; [2024/01/15]
    Assets:Checking

P 2024/03/05 AAPL $170
"""
for option in ('--pivot payee', '--pivot-only payee', '--account account', '--payee payee', '--date date'):
    for mode in ('-X EUR', '-V'):
        check(dated_buy, f'bal {mode} --unrealized {option}')
for option in ('--date [2024/01/15]', '--date [2024/03/06]', '--pivot payee --unrealized-gains Equity:Delta',
               '--payee payee Brokerage', '--payee payee Checking', '--payee payee --now 2024/01/14'):
    check(dated_buy, 'bal -X EUR --unrealized ' + option)
for variant in ('P 2023/12/01 AAPL $120\n' + dated_buy,
                dated_buy.replace('0.80', '1.10'), dated_buy.replace('$170', '$110'),
                dated_buy.replace('  ; [2024/01/15]', '').replace('Assets:Checking', 'Assets:Checking  ; [2024/01/15]'),
                dated_buy + '\n2024/02/01 Coffee\n    Food  $5\n    Cash\n',
                dated_buy + '\n2024/03/10 Coffee\n    Food  $5\n    Cash\n'):
    check(variant, 'bal -X EUR --unrealized --payee payee')

# Only ordinary transfers use the posting-date quote. Suppressing
# revaluation leaves no synthetic transfer, even with a custom pivot.
for flags in ('--no-revalued', '--invert', '--invert Checking', '--end 2024/02/01',
              '--begin 2024/01/04', '--now 2024/01/05'):
    check(dated_buy, 'bal -X EUR --unrealized --payee payee ' + flags)
check(dated_buy.replace('01/15', '01/01'), 'bal -X EUR --unrealized --payee payee --invert')

# Inferred exchanges use the exact amount of the other side.
def basis_check(case, data, args):
    check(data, ' '.join(args), empty=case == 'reversed', pair=case)


for name in ('3314_exchange', '3314_parens', 'xact-price-inference-hours'):
    path = Path('upstream/ledger/test/regress') / (name + '.test')
    data = path.read_text().split('\ntest ')[0]
    args = ['bal', '--flat', '--basis'] if name.startswith('3314') else ['bal', '--basis']
    basis_check(name, data, args)

for real, virtual, memo in product([False, True], repeat=3):
    if not (real or virtual):
        continue
    data = '2025/01/01 Loan\n'
    if real:
        data += '    A  1 EUR\n'
    if virtual:
        data += '    [X]  2 EUR\n'
    if memo:
        data += '    (Memo)  1 GBP @ $3\n'
    if real:
        data += '    B  $-7.00\n'
    if virtual:
        data += '    [Y]  $-18.00\n'
    for arg in (['bal', '--flat', '--basis'], ['bal', '--flat'], ['bal', '--basis', '--no-total']):
        basis_check(str((real, virtual, memo)), data, arg)
for legs in (('A  1 EUR', 'B  $-3'), ('A  $-3', 'B  1 EUR'), ('A  2 EUR @ $3', 'B  $-6'),
             ('A  1 EUR', 'B'), ('A  2 EUR', 'B  -2 EUR'), ('A  1 EUR', 'B  $-3', '[X]  1 USD @ $7', '[Y]  $-7')):
    for flag in ('', 'P 2024/01/01 EUR $2\n'):
        data = flag + '2025/01/01 Trade\n    ' + '\n    '.join(legs) + '\n'
        basis_check(str(legs) + flag, data, ['bal', '--flat', '--basis'])

order = '2025/01/02 Trade\n    B  $-7\n    A  1 EUR\n'
for leg in ('2 ABC @ $3', '2 ABC @@ $6', '2 ABC', '2 ABC (@) $3'):
    data = f'2025/01/01 Hold\n    Hold  {leg}\n    Other  $-6\n\n' + order
    basis_check('prior-' + leg, data, ['bal', '--basis', 'B'])
simple = '2025/01/01 Trade\n    A  1 EUR\n    B  $-7\n'
for opt in ('--basis -O', '--basis --quantity', '--basis --amount amount', '-O -B', '--amount amount --basis'):
    basis_check(opt, simple, ['bal', *opt.split()])
basis_check('reversed', simple + '\n2025/01/02 Trade\n    B  $7\n    A  -1 EUR\n', ['bal', '--basis'])
basis_check('same-transaction', simple + '    [X]  $6\n    [Y]  -2 ABC\n', ['bal', '--basis'])
for kind in ('{}', '[{}]'):
    legs = [('Zero', '$0'), ('A', '2 EUR'), ('B', '$-7')]
    data = '2025/01/01 Trade\n' + ''.join('    ' + kind.format(a) + '  ' + amt + '\n' for a, amt in legs)
    basis_check('zero-' + kind, data, ['bal', '--basis', 'A'])

Path(sys.argv[2]).write_text(json.dumps(rows, indent=2))
print('fx', sum(r['match'] for r in rows), len(rows))
sys.exit(int(not all(r['match'] for r in rows)))
