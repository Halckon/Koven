"""Valuation variants derived from the pinned Ledger fixture tree."""


def cases(test):
    def fixture(name):
        return (test/(name+'.test')).read_text().split('\ntest ')[0]+'\n'
    simple = fixture('baseline/dir-commodity-value')
    chain = fixture('regress/2321')
    dated = chain.replace('2024-01-05 Buy', 'P 2024/01/01 "N1" $5.00\nP 2024/02/01 "N1" $7.00\n\n2024-01-05 Buy')
    yield 'fixed', simple, 'reg food -X EUR --now=2012-03-15'
    for mode in ['reg food -X XXX', 'reg food -V', 'bal -X USD']:
        yield 'fixed', simple, mode
    for target in ['N3','N2','N1','N4','XXX']:
        yield 'chain', chain, 'reg -X '+target
    for mode in ['reg', 'reg -V', 'bal -V', 'bal -X XXX']:
        yield 'chain', chain, mode
    for mode in ['reg -X $', 'bal -X $ --now 2024/01/15', 'bal -X $ --now 2024/02/15',
                 'bal -V --now 2024/02/15', 'reg -V', 'reg -X XXX', 'reg -X N1']:
        yield 'dated', dated, mode
    for factor in ['-2', '2.50']:
        data = chain.replace('market(2 "N1"', f'market({factor} "N1"').replace('1 "N4"', '-3 "N4"')
        yield 'signed '+factor, data, 'reg -X N1'
    for mode in ['reg -X EUR', 'bal -V', 'reg -X N1']:
        yield 'fixed tail', dated.replace('commodity N1','commodity N1\n    value 10 EUR'), mode
    literal = 'commodity AAA\n    value 2.50 EUR\n\n2024/01/05 Buy\n    Assets    3 AAA\n    Equity\n'
    for prefix in ['P 2024/01/01 DDD 5 EUR\n', 'commodity EUR\n    format EUR1\n',
                   'commodity EUR\n    format EUR1.000\n', '2024/01/01 Test\n    A    1 EUR\n    B\n\n']:
        yield 'style', prefix+literal, 'reg -X EUR'
    yield 'precision', 'commodity EUR\n    format 1.00 EUR\n'+literal.replace('2.50 EUR', '2 EUR').replace('3 AAA', '3.25 AAA'), 'reg -V'
    for cost in ('EUR2', 'EUR2.50', '2.50 EUR', 'EUR 2.50', '2.50EUR'):
        for units in ('3 EUR', '3EUR', 'EUR3', 'EUR 3'):
            for command in ('reg', 'reg -V'):
                yield 'unvalued style', literal.replace('3 AAA', units).replace('2.50 EUR', cost), command
    yield 'negative literal', literal.replace('2.50 EUR', '-2.50 EUR'), 'reg -V'
    yield 'price graph', dated.replace('2024-01-05 Buy', 'P 2024/01/02 $ 3 EUR\n\n2024-01-05 Buy'), 'reg -X EUR'
    yield 'alias target', chain.replace('commodity N1','commodity N1\n    alias FOO\n    value 3 EUR'), 'reg -X FOO'
    yield 'alias value', 'commodity EUR\n    alias FOO\n'+literal.replace('2.50 EUR','2 FOO'), 'reg -V'
    yield 'compact', chain.replace(', ',','), 'reg -X N1'
    yield 'lazy', fixture('regress/cov6-textdir-commodity-value'), 'bal Expenses'
    yield 'identity', chain.replace('market(2 "N3", d, t)', 'myfunc_unknown'), 'reg -X N4'


def rejects():
    cycle = '''commodity AAA
    value s, d, t -> market(2 BBB, d, t)
commodity BBB
    value s, d, t -> market(2 AAA, d, t)

2024/01/05 Buy
    Assets    1 AAA
    Equity
'''
    for mode in ['reg -X USD', 'bal -V']:
        yield 'cycle', cycle, mode
    yield 'self', cycle.replace('2 BBB','2 AAA'), 'reg -V'
    for expression in ['1 EUR + 2 USD', 's, d, t -> market(2 BBB, t, d)', 's, d, t -> market(2 BBB + 1 BBB, d, t)']:
        yield 'expression', cycle.replace('s, d, t -> market(2 BBB, d, t)',expression), 'reg -X USD'
    for target in ['BBB,USD', 'AAA:BBB', 'BBB!']:
        yield 'multi', cycle, 'reg -X '+target
