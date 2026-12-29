"""Ledger gain pairs, unpriced historical balances and injected postings."""
from itertools import product
import shlex


def lots():
    for kind, lot in [('trade','@ $5.00'),('virtual','(@) $5.00'),('fixed','{=$5.00} @ $5.00'),('cost','{$5.00} @ $5.00')]:
        journal = f"""P 2024/01/01 DEF $5.00
P 2024/02/01 DEF $8.00
P 2024/03/01 DEF $4.00
P 2024/04/01 DEF $9.00

2024/01/01 Buy
    Assets:Stock   10 DEF {lot}
    Assets:Cash

2024/02/01 More
    Assets:Stock   2 DEF @ $8.00
    Assets:Cash
""".encode()
        options = ("", "--empty", "--subtotal", "-H", "--end 2024/01/20", "-X $", "-V --unrealized", "--invert")
        for cmd, date, flags in product(("bal", "reg"), ("2024/02/12", "2024/03/21"), options):
            if cmd == "bal" and flags == "--subtotal":
                continue
            yield f'{kind}-{cmd}-{date}-{flags}',journal,[cmd,'--plopen','--now',date,*flags.split(),'Stock']


def mixed():
    for lot, price in product(('@ $5.00','(@) $5.00','{$5.00}','{=$5.00}',''),('','P 2024/02/01 DEF $8.00','P 2024/02/01 DEF 8.00 EUR')):
        data = f'2024/01/01 Buy\n    Assets:Stock   10 DEF {lot}\n    Assets:Cash\n\n{price}\n'.encode()
        for cmd, flags in product(('bal','reg'),('', '--empty','-X $','-X EUR')):
            yield f'{lot} / {price} / {cmd} / {flags}',data,[cmd,'--plopen','--now','2024/03/01',*flags.split(),'Stock']


def history(tests):
    base = """D 1.00 USD
P 2021-02-03 ABC 1.2345 USD
2021-01-05 First
    Assets  4 ABC
    Income

2021-02-11 Second
    Assets  6 ABC
    Income
"""
    third = base + """
P 2021-03-02 ABC 2.00 USD
2021-03-04 Third
    Assets  2 ABC
    Income

P 2021-04-01 ABC 5.00 USD
"""
    reverse = (tests / 'regress/coverage-history-revalued.test').read_text().split('\ntest ', 1)[0]+'\n'
    reverse = reverse.replace('EUR','XYZ').replace('1.10','1.00').replace('1.20','2.00')
    options = 'reg Assets -X USD -H'
    for name, journal, args in [
        ('reverse-default',reverse,'reg Expenses --revalued -X XYZ'),
        ('reverse-prefix','commodity XYZ\n    format XYZ 1000.00\n\n'+reverse,'reg Expenses --revalued -X XYZ'),
        ('reverse-suffix','commodity XYZ\n    format 1000.00 XYZ\n\n'+reverse,'reg Expenses --revalued -X XYZ'),
        ('changed',base,options),
        ('negative',base,options.replace('Assets','Income')),
        ('no-market',base,'reg Assets -H'),
        ('unpriced',base.replace('P 2021',';P 2021'),options),
        ('cutoff',base,options+' -e 2021/02/09'),
        ('selected',base,options+' -b 2021/02/01'),
        ('ignored',base.replace('2021-02-11','2021-02-05 Ignored\n    Bank  1 ABC\n    Income\n\n2021-02-11'),options),
        ('known',third.replace('2021-02-03','2021-01-01'),options),
        ('zero',third.replace('1.2345','0.00'),options),
        ('many',third,options),
        ('cancel',third.replace('2021-02-11','2021-01-11').replace('6 ABC','-4 ABC'),options),
        ('accumulate',third.replace('2021-02-11','2021-01-11'),options),
        ('live',base,'reg Assets -X USD'),
        ('market',third,'reg Assets -H -V'),
        ('hidden',third,options+' --no-revalued'),
        ('only',third,options+' --revalued-only'),
        ('unround',third,options+' --unround'),
        ('tail',third,options+' --tail 2'),
        ('head',third,options+' --head 2'),
        ('many-sources',base.replace('2021-02-11', 'P 2021-02-04 DEF 2.00 USD\n2021-01-15 Extra\n    Assets  4 DEF\n    Income\n\n2021-02-11'),options),
        ('balance',base,'bal Assets -X USD -H'),
        ('balance-end',third,'bal Assets -X USD -H -e 2021/02/05'),
        ('balance-now',third,'bal Assets -X USD -H --now=2021/01/25'),
        ('balance-later',third,'bal Assets -X USD -H'),
        ('balance-later-market',third,'bal Assets -V -H'),
        ('balance-alone',third,'bal Assets -H'),
    ]:
        yield "history-"+name, journal.encode(), shlex.split(args)


def injections(tests):
    base = """2024-05-01 Buy
    ; Fee: $3.50
    ; Extra:: $2.50
    Expenses:Food    $10.00
    ; Fee:: $1.00
    Expenses:Snack    $5.00
    Assets:Cash
"""
    small = """2024/01/02 Buy
    ; Fee: $2.00
    Assets:Broker  3 ABC @ $2.00
    Assets:Cash   $-6.00

P 2024/02/01 ABC $4.00
"""
    lot = (tests / 'regress/print-inject-lot-total.test').read_text().split('\ntest ',1)[0]+'\n'
    stock = """2024/01/02 Buy
    Assets:Broker  3 ABC @ $2.00
        ; Fee: 2 ABC
    Assets:Cash   $-6.00

P 2024/02/01 ABC $4.00
"""
    for name, journal, args in [
        ('day',base.replace('Fee:: $1.00','[2024/05/02]\n    ; Fee:: $1.00'),'reg --inject Fee'),
        ('actual',base,'reg --inject Fee --actual'),
        ('ledger-limit',base,'reg --inject Fee -l "account =~ /Snack/"'),
        ('currency-style',base.replace('$1.00','$1.350'),'reg --inject Fee'),
        ('date',base,'reg --inject Fee -e 2024/04/01'),
        ('prefix',base,'reg --inject Fee --head 2'),
        ('term',base,'reg --inject Fee --tail 2'),
        ('generated',base,"reg --inject Fee --format '%(account) %(actual) %(generated) %(amount)\\n'"),
        ('charge',small,'bal -V --unrealized --inject Fee --now 2024/03/01'),
        ('charge-X',small,"bal -X '$' --unrealized --inject Fee --now 2024/03/01"),
        ('print-hidden',base,'print --inject Fee'),
        ('print-date',base.replace('Fee:: $1.00','[2024/05/02]\n    ; Fee:: $1.00'),'print --inject Fee --generated'),
        ('empty-missing',base,'bal --inject Fee,Missing --empty'),
        ('pairs',base,'reg --inject Fee --inject Extra'),
        ('colon',base.replace('Fee:: $1.00','Fee:Tax: $1.00'),'reg --inject Fee:Tax'),
        ('twice',base+'\n'+base,'reg --inject Fee'),
        ('two-tags',base,'reg --inject Fee,Extra'),
        ('fallback',base,'reg --inject Fee,Extra Assets'),
        ('filter-first',base,'reg --inject Fee Food'),
        ('no-match',base,'reg --inject Fee Fee'),
        ('repeat',base,'reg --inject Fee,Fee'),
        ('blank',base,'reg --inject ,Fee,,Extra,'),
        ('caseless',base,'reg --inject fee'),
        ('negative',base.replace('$1.00','-$1.20'),'reg --inject Fee'),
        ('typed',base.replace('$1.00','2 + 3'),'reg --inject Fee'),
        ('typed-currency',base.replace('$1.00','$2 + $3'),'reg --inject Fee'),
        ('missing',base,'reg --inject Missing'),
        ('boolean',base.replace('Fee:: $1.00',':Fee:'),'reg --inject Fee'),
        ('zero',base.replace('$1.00','$0.00'),'reg --inject Fee'),
        ('zero-show',base.replace('$1.00','$0.00'),'reg --inject Fee --empty'),
        ('other-unit',base.replace('$1.00','2.50 EUR'),'reg --inject Fee'),
        ('balance',base,'bal --inject Fee,Extra'),
        ('balance-flat',base,'bal --flat --inject Fee,Extra'),
        ('balance-filtered',base,'bal Assets --inject Fee,Extra'),
        ('balance-empty',base,'bal --empty --inject Fee,Extra'),
        ('accounts',base,'accounts --inject Fee,Extra'),
        ('counts',base,'accounts --count --inject Fee,Extra'),
        ('print',base,'print --inject Fee,Extra --generated Snack'),
        ('lot-basis',lot,'reg --inject Bonus -B'),
        ('lot-price',lot,'reg --inject Bonus -I'),
        ('stock-basis',stock,'reg --inject Fee -B'),
        ('stock-price',stock,'reg --inject Fee -I'),
        ('stock-value',stock,'reg --inject Fee -V --now 2024/02/02'),
        ('stock-gains',stock,'bal --inject Fee -V --unrealized --now 2024/02/02'),
        ('no-inject',base,'reg'),
        ('stock-control',stock,'bal -V --unrealized --now 2024/02/02'),
    ]:
        yield name, journal.encode(), shlex.split(args)


def cases(tests):
    yield from lots()
    yield from mixed()
    yield from history(tests)
    yield from injections(tests)
    # Explicit --round must not create an adjustment on a cancelling pair.
    # A price without a USD posting must not change the default prefix.
    pair = """P 2021-01-01 ABC 1.005 USD
2021-01-05 First
    Assets  1 ABC
    Income

2021-02-11 Second
    Assets  1 ABC
    Income
"""
    cancel = "D 1.00 USD\n"+pair.replace("Second\n    Assets  1", "Second\n    Assets  -1")
    yield "round-cancel", cancel.encode(), ["reg", "Assets", "-X", "USD", "-H", "--round"]
    yield "implicit-style", pair.encode(), ["reg", "Assets", "-X", "USD", "-H"]
    # No intermediate rounding of partial units or the running gain.
    for n, price in product((1, 2), ("1.00", "1.01")):
        trade = f"2024/01/10 Buy\n    Stock  0.5 ABC @ {price} USD\n    Other\n"
        journal = "D 1.00 USD\nP 2024/02/23 ABC 2.01 USD\n"+trade
        if n == 2:
            journal += "\n"+trade.replace("01/10", "01/15")
        for command in ("bal", "reg"):
            yield f"fraction-{n}-{price}-{command}", journal.encode(), [
                command, "--plopen", "--now", "2024/03/01", "Stock"]
    for label, expr in enumerate(("$10 / 2 + $2", "$10 + $4 / 2", "10 - 4 / 2", "10 / 2 / 5",
                                  "($10 / 2) + $2", "$10 / 2 * 3", "10 * $1.11 / 2")):
        data = f"2024/01/01 Buy\n    Assets  ({expr})\n    Cash\n".encode()
        yield f"arithmetic-{label}", data, ["bal", "Assets"]
    for label, fee in enumerate((": $1.00 / 3", ": amount * 0.05", " $2.00\n      ; Fee: $3.00")):
        data = f"2024/01/01 Buy\n    Assets  $100.00\n      ; Fee:{fee}\n    Cash\n".encode()
        for report in ("reg", "bal"):
            yield f"tag-{label}-{report}", data, [report, "--inject", "Fee"]
    # The quotient must stay exact until the final multiplication.
    for sign in ("", "-"):
        for order,expr in enumerate((f"${sign}1.00 / 3 * 1.515", f"${sign}1.00 * 1.515 / 3",
                                     f"(${sign}1.00 / 3) * 1.515", f"${sign}10 + $2", f"${sign}10")):
            for item in ("posting","tag"):
                value = f"({expr})" if item == "posting" else f"$100.00\n      ; Fee:: {expr}"
                source = f"2024/01/01 Buy\n    Assets  {value}\n    Cash\n".encode()
                args = ["bal", "Assets"] if item == "posting" else ["bal", "--inject", "Fee"]
                yield f"quotient-{item}-{sign}{order}",source,args
