"""Check nested calls, mixed amounts, repeated calls and parameter scopes."""
from pathlib import Path
from hashlib import sha256
import json
import subprocess
import sys

def calls():
    for name,fn in [('add','a + b'),('sub','a - b'),('mul','a*b'),('larger','a > b ? a : b')]:
        for x,y in [('5','8'),('12','-3'),('1/3','1/6'),('2+3','2*3')]:
            yield f'{name}(a, b) = {fn}; {name}({x}, {y})'
            yield f'((a,b) -> {fn})({x}, {y})'
    yield from (
        'answer()=1/3; answer()*3', 'foo()=(1, 2);foo()', 'foo()=1 USD+2 EUR;foo()',
        'answer()=42;answer', 'x=5; foo()=x; x=6; foo()',
        't=9;acc(n)=(t=t+n;t);(acc(1),acc(2),acc(3),t)',
        'acc(n)=(t=t+n;t);acc(1);acc(2)',
        'acc(n)=(t=t+n;t);accb(n)=(t=t+n;t);(acc(1),accb(2),acc(3))',
        'inc(n)=(n=n+1;n);inc(3)', 'add(x,y)=x+y;add((1, 2))',
        'a=(1, 2); add(x,y)=x+y;add(a)', 'plus(x,y)=x+y;plus((1, 2), (3, 4))',
        'abc=4', 'x=2; x=3', 'x=2; x=x+1; x', 'n=n+1;n', 'n;n=n+1;n','x=x;x',
        'sq(x)=x*x','sq(x)=x*x; sq(1+2)', 'foo(x)=x+x;foo(1/3)*3',
        'x=10;inc(x)=x+1;inc(4);x','k=2;addk(x)=x+k;k=3;addk(1)',
        'x=3; inc(a)=(x=a; x+1); inc(7);x','add(x,y)=x+y;add(3,)',
        'add(x,y)=x+y;add(3,4)','add(x,y)=x+y;add()','inc(n)=n + 1; inc()',
        'plus(x, y)=x+y;plus(1, null)','foo(x,y)=y;foo(1)','foo(x)=x;foo()',
        'twice(fn, x)=fn(fn(x));twice((x -> x * 2),3)',
        'sq(n)=n*n; apply(fn,x)=fn(x); apply(sq, 4)',
        'inc(x)=x+1; dec(x)=x - 1; inc(dec(33))','inc(n)=n+1; (inc)(4)',
        'inc(x)=x+1;twice(x)=inc(inc(x));twice(4)','fn=(x -> x+2);fn(8)',
        'foo(x)=x+1;foo','a, b -> a+b', 'x -> x', 'x -> x + 1*3',
        '(x -> x + 1)(2+3)', '(x -> x)(1,2)', '((x,y) -> x+y)(1, 2)',
        'dbl(x) = x * 2; dbl($2.50)', 'sum(a,b)=a+b;sum(1 USD, 3 EUR)',
        'pay(x)=(t=x/3;t*3);pay(10)', 'outer(n)=(t=n*2;t+1);outer(4)+outer(3)',
        'id(x)=x;id("a, b")', 'id(x)=x;id("->")','id(x)=x;id("a;b")',
        'id(x)=x;id("a(b)c")','id(x)=x;id("中")','foo(x,y)=x;foo(false, true)',
        'x=2;inc(x)=x+1;inc(x) + x','x=3; foo(x)=x;foo(9);x',
        'keep(x)=x;keep(2+3*4)', 'id(a)=a;id([2024/04/30])',
        'inc(x)=x + 1;inc(inc(inc(4)))','x = 1; (x,2)',
        'foo(x,y)=y(1, 2, 3);foo(amount_expr, (s,d,t -> t))',
    )

def errors():
    yield from ('x = "foo"; x(42)', 'count=5; count(2)', 'foo(x)=x;foo(1, 2, 3)',
                'foo(x)=x;foo(1, 2+3)', 'foo(x)=x;foo(1, "abc")', 'answer()=42;answer(5)',
                'a=2; foo(x) = x+a; foo(1, 2)', 'rec = n -> rec(n+1); rec(2)')


def flags():
    yield ['eval', '--'], 0
    yield ['eval', '--', '-5', '+', '3'], 0
    yield ['eval', '1', '--', '-', '2'], 0
    yield ['eval', '--', '-', '42'], 0
    yield ['eval', '--now', '2030/06/15', '--', '-today'], 1
    yield ['--ignore-diacritics', 'eval', '"École" ==~ /(e)(c)/'], 0
    yield ['eval', '--', '-0'], 0
    yield ['eval', '--', '-12.50 USD'], 0
    yield ['eval', '--', '-$10.50 + $1.25'], 0
    yield ['eval', '--', '-$-1.00'], 0
    yield ['eval', '--', '-($-2.00)'], 0
    yield ['eval', '--', '-5 < -2'], 0
    yield ['eval', '--', '-1-2'], 0
    yield ['eval', '--', '-1 * -3 + -2'], 0
    yield ['eval', '--', '-(-3)'], 0
    yield ['eval', '--', '-true and 4'], 0
    yield ['eval', '--', '-false or 5'], 0
    yield ['eval', '--', '-(1>2)'], 0
    yield ['eval', '--', '-true == false'], 0
    yield ['eval', '--', '-false == true'], 0
    yield ['eval', '--', '-null'], 0
    yield ['eval', '--', '-[2025-09-21]'], 1
    yield ['eval', '--', '--1'], 1
    yield ['eval', '--', '--color'], 1
    yield ['eval', '--', '-'], 1
    yield ['eval', 'x=4; x-1'], 0
    yield ['eval', 'x=4; x -1'], 0
    yield ['eval', 'x=4; x - 1'], 0
    yield ['eval', '5 - -3'], 0
    yield ['eval', '1 + (-4)'], 0
    yield ['eval', '(-true, -false)'], 0
    yield ['eval', '(-1 USD + 2 EUR)'], 0
    yield ['eval', 'x = true; -x'], 0
    yield ['eval', '(-true) == false'], 0
    yield ['eval', '"abc" ==~ /x/'], 0
    yield ['eval', '"abc" ==~ /x/ == false'], 0
    yield ['eval', '"abc" ==~ /b/'], 0
    yield ['eval', '"abc" ==~ /b(c)?(d)?/'], 0
    yield ['eval', '"ab" ==~ /(B)/'], 0
    yield ['eval', '"abc" ==~ /^/'], 0
    yield ['eval', '"abc" ==~ /^/ or 3'], 0
    yield ['eval', '"abc" ==~ /(.)/ or 3'], 0
    yield ['eval', '"abc" ==~ /(.)/ and 3'], 0
    yield ['eval', '"abc" ==~ /x/ and 3'], 0
    yield ['eval', '"abc" ==~ /(.)(.)/'], 0
    yield ['eval', '"abc" ==~ /b/ == "b"'], 0
    yield ['eval', '"abc" ==~ /b/ ? 1 : 2'], 0
    yield ['eval', 'str("abc" ==~ /(a)(b)/)'], 0
    yield ['eval', '("abc" ==~ /(a)/) == ("a", "a")'], 0
    yield ['eval', '"abc" ==~ /a/ or 1/0'], 0
    yield ['eval', '"a" ==~ /xyz/ and 1/0'], 0
    yield ['eval', '("abc" ==~ /a/) + "!"'], 0
    yield ['eval', '"abc" ==~ /a/ and "def" ==~ /d/'], 0
    yield ['eval', '"abc"==~/B/'], 0
    yield ['eval', '"abc" ==~ /a|b/'], 0
    yield ['eval', '"a==~b" ==~ /(==~)/'], 0
    yield ['eval', '"abc" ==~ /(x)?b/'], 0
    yield ['eval', 'm = /b/; "abc" ==~ m'], 0
    yield ['eval', '"abc" ==~ /b/ or "abc" ==~ /a/'], 0
    yield ['eval', 'true ==~ /t/'], 0
    yield ['eval', '12 ==~ /1/'], 0
    yield ['eval', '7 / 2'], 0
    yield ['eval', '"a" =~ /a/ and "b" !~ /a/'], 0
    yield ['eval', '"abc" ==~ /([a-z]+)/'], 0
    yield ['eval', '"abc" ==~ /(?:a)(b)/'], 0
    yield ['eval', '"a,b" ==~ /(a,b)/'], 0
    yield ['eval', 'str("a,b" ==~ /(a,b)/)'], 0
    yield ['eval', '"ab" ==~ /(z)?a(b)/'], 0
    yield ['eval', '"x/ab" ==~ /\\/(ab)/'], 0
    yield ['eval', '"abc" ==~ /[bc]+/'], 0
    yield ['eval', '"abc" ==~ /(.)+/'], 0
    yield ['eval', '"abc" ==~ /a(b|bc)/'], 0
    yield ['eval', '("abc" ==~ /(a)(b)/, 1)'], 0
    yield ['eval', '("abc" ==~ /x/,1)'], 0
    yield ['eval', '("abc" ==~ /a/, 1)'], 0
    yield ['eval', '("a" ==~ /a/, "b" ==~ /B/)'], 0
    yield ['eval', '"abc" ==~ /a/ == "a" or 2'], 0
    yield ['eval', '10.00 USD ==~ /[0-9]+/'], 0
    yield ['eval', '(1, 2) ==~ /[0-9]+/'], 0
    yield ['eval', '"abc" ==~ /b/ if true else "n"'], 0
    yield ['eval', 'x="abc" ==~ /a/; x'], 0
    yield ['eval', '"" ==~ /^$/'], 0
    yield ['eval', 'str("aaa" ==~ /a{1,2}/)'], 0
    yield ['eval', 'str("aaa" ==~ /a,b/)'], 0
    yield ['eval', 'str("a,b" ==~ /a,b/)'], 0
    yield ['eval', 'true ? "x" ==~ /:/ : 1'], 0
    yield ['eval', 'false ? "x" ==~ /:/ : 1'], 0
    yield ['eval', '1 if "a else b" ==~ / else / else 0'], 0
    yield ['eval', '1 if "abc" ==~ / else / else 0'], 0
    yield ['eval', '1 if "abc" ==~ /b/ else 0'], 0
    yield ['eval', '"hello" ==~ /(?:(lo))/'], 0
    yield ['eval', '"aaa" ==~ /a*/'], 0
    yield ['eval', '3 ==~ /3/ or 4'], 0
    yield ['eval', '"abc" ==~ /a/ == "a" and 2'], 0
    yield ['eval', '"abc" ==~ /a/ == "b" or 2'], 0
    yield ['eval', '"a" ==~ /b/ ? 1 : 2'], 0
    yield ['eval', '"ab" ==~ /b/ ? "a" : "b"'], 0
    yield ['--now=2030/06/15', 'eval', '--', '--5 '], 1
    yield ['--now=2030/06/15', 'eval', '--', ' --5'], 1
    yield ['--now=2030/06/15', 'eval', '--', ' - -5 '], 1
    yield ['--now=2030/06/15', 'eval', '--', ' --'], 1
    yield ['--now=2030/06/15', 'eval', '--', '-- '], 1
    yield ['--now=2030/06/15', 'eval', '--', '- '], 1
    yield ['--now=2030/06/15', 'eval', '--', ' -'], 1
    yield ['--now=2030/06/15', 'eval', '--', ' - '], 1
    yield ['--now=2030/06/15', 'eval', '--', '- - '], 1
    yield ['--now=2030/06/15', 'eval', '--', ' - - '], 1
    yield ['--now=2030/06/15', 'eval', '--', '--'], 1
    yield ['--now=2030/06/15', 'eval', '--', '--foo'], 1
    yield ['--now=2030/06/15', 'eval', '--', '- -x'], 1
    yield ['--now=2030/06/15', 'eval', '--', '-  -'], 1
    yield ['--now=2030/06/15', 'eval', '--', '-  -  '], 1
    yield ['--now=2030/06/15', 'eval', '--', ' -[2025/01/01] '], 1
    yield ['--now=2030/06/15', 'eval', '--', '- [2025/01/01]'], 1
    yield ['--now=2030/06/15', 'eval', '--', ' -now  '], 1


def options():
    yield ['eval', 'options().lot_dates']
    yield ['eval', 'options.group_by']
    yield ['eval', '(options().generated, options.quarterly, options.only, options.group_by_)']
    yield ['eval', 'is_seq(1, 2)']
    yield ['eval', 'is_seq((1, 2))']
    yield ['eval', 'is_seq()']
    yield ['eval', 'is_seq(to_sequence(null))']
    yield ['eval', 'to_sequence(null)']
    yield ['eval', 'to_sequence(true)']
    yield ['eval', 'to_sequence((1, 2))']
    yield ['eval', 'to_sequence((1, 2) * 2)']
    yield ['eval', 'to_sequence((1, 2), 3)']
    yield ['eval', 'to_sequence(1, 2)']
    yield ['eval', 'to_sequence(to_sequence(12))']
    yield ['eval', 'is_seq(to_sequence(2))']
    yield ['eval', 'get_at(to_sequence(9), 0)']
    yield ['eval', 'get_at(to_sequence(9), 1) or 5']
    yield ['eval', 'get_at((1, "two", 3 EUR), 1)']
    yield ['eval', 'get_at((1, "two", 3 EUR), 2)']
    yield ['eval', 'get_at((1, 2), -1)']
    yield ['eval', 'get_at((1, 2), 3) or 12']
    yield ['eval', 'get_at((1, 2), 0.5)']
    yield ['eval', 'get_at((1, 2), 0.51)']
    yield ['eval', 'get_at((1, 2), "1")']
    yield ['eval', 'get_at((1, 2), true)']
    yield ['eval', 'get_at((1, 2), 1) + 9']
    yield ['eval', 'get_at((1, (2, 3)), 1)']
    yield ['eval', 'is_seq(get_at((1, (2, 3)), 1))']
    yield ['eval', 'top_amount((2 EUR + 1 AUD, 42))']
    yield ['eval', 'top_amount(2 EUR + $10.00)']
    yield ['eval', 'top_amount(to_sequence(2))']
    yield ['eval', 'top_amount("abc")']
    yield ['eval', 'rounded(($1.20, 2))']
    yield ['eval', 'rounded($1.00 / 3) * 3']
    yield ['eval', 'roundto_commodity($1.00 / 3) * 3']
    yield ['eval', 'roundto_commodity($3.05 / 2)']
    yield ['eval', 'roundto_commodity($2 / 3) * 3']
    yield ['eval', 'roundto_commodity(($1.00 / 3, 2)) * 3']
    yield ['eval', 'roundto_commodity($1.00 / 3 + 1.00 EUR / 3) * 3']
    yield ['eval', 'roundto_commodity(2.341)']
    yield ['eval', 'rounded(to_sequence(10))']
    yield ['--generated', '--gain', '--immediate', '--related', '--invert', '--lot-dates', '--quarterly', '--subtotal', 'eval', '(generated, gain, immediate, related, invert, lot_dates, quarterly, subtotal)']
    yield ['--generated', '--gain', '--immediate', '--related', '--invert', '--lot-dates', '--quarterly', '--subtotal', 'eval', 'options().generated and options.gain']
    yield ['--generated', '--gain', '--immediate', '--related', '--invert', '--lot-dates', '--quarterly', '--subtotal', 'eval', 'quarterly()']
    yield ['--related-all', '--group-by', 'payee', '--lots', 'eval', '(options.related, lot_dates, group_by_, options().group_by)']
    yield ['--related-all', '--group-by', 'payee', '--lots', 'eval', 'options.group_by_()']
    yield ['--group-by', 'payee', '--no-group-by', 'eval', 'group_by_']
    yield ['--lot-tags', '--flat', '--monthly', 'eval', '(lot_tags, lot_notes, flat, monthly)']

    yield ['eval', 'to_sequence(0) or 2']
    yield ['eval', 'to_sequence(null) or 2']
    yield ['eval', 'to_boolean(to_sequence(false))']
    yield ['eval', 'is_seq(to_sequence(12) * 3)']
    yield ['eval', 'is_seq(to_sequence(10) + to_sequence(20))']
    yield ['eval', 'is_seq(roundto(to_sequence(1.23), 2))']
    yield ['eval', 'is_seq(1,)']
    yield ['eval', 'is_seq((1,))']
    yield ['eval', 'to_sequence((1, 2) + (3, 4))']
    yield ['eval', 'to_sequence(((1, 2)))']
    yield ['eval', 'to_sequence((1,2))']
    yield ['eval', 'is_seq(1,2)']
    yield ['eval', 'get_at((1,2),0)']
    yield ['eval', 'get_at((1, 2),0)']
    yield ['eval', 'get_at(42, 1) + 4']
    yield ['eval', 'get_at((1, 2), 0) == 1']
    yield ['eval', 'get_at((1, 2), 0.49)']
    yield ['eval', 'get_at((1, 2), 1.5)']
    yield ['eval', 'get_at((1, 2), 1.1)']
    yield ['eval', 'get_at((1, 2), null)']
    yield ['eval', 'get_at((1, (4, 5)), 1)']
    yield ['eval', 'get_at((1, (4, 5)), 1) * 3']
    yield ['eval', 'get_at((1, to_sequence(9)), 1)']
    yield ['eval', 'top_amount((2 + $1.00, 4))']
    yield ['eval', 'top_amount((5 USD + 2 EUR, 4))']
    yield ['eval', 'top_amount(2 EUR + 0 AUD)']
    yield ['eval', 'top_amount(0 EUR + $0)']
    yield ['eval', 'top_amount($1 + 2 EUR - $1)']
    yield ['eval', 'top_amount(1 AUD + 2 EUR - 1 AUD)']
    yield ['eval', 'options.lot_dates()']
    yield ['eval', 'options().lot_dates()']
    yield ['eval', 'options().color']
    yield ['eval', 'options().group_by_']
    yield ['eval', 'options()']
    yield ['eval', 'options']
    yield ['eval', '(options, options())']
    yield ['eval', '(true, 2, options)']
    yield ['eval', 'to_sequence(options)']
    yield ['eval', 'options().only_ == ""']
    yield ['eval', 'get_at((9 AUD, "好"), 1)']
    yield ['eval', '(get_at(9, 5), 1)']
    yield ['eval', 'is_seq(to_sequence(1) + 42)']
    yield ['eval', 'is_seq((true, false))']
    yield ['eval', 'is_seq((1, 2) + 3)']
    yield ['eval', 'roundto_commodity($-3.05 / 2)']
    yield ['eval', 'roundto_commodity(1.00 USD / 3) * 3']
    yield ['eval', 'roundto_commodity(1.00 USD / 3 + 2.00 EUR / 3) * 3']
    yield ['eval', 'rounded((1, (2, 3)))']
    yield ['eval', 'is_seq(rounded((1, (2, 3))))']

    yield ['--basis', 'eval', '(revalued, basis)']
    yield ['--detail', 'eval', '(detail, rich_data)']
    yield ['--exchange', 'EUR', 'eval', 'revalued']
    yield ['--gain', 'eval', '(gain, revalued, related)']
    yield ['--market', 'eval', '(revalued, gain)']
    yield ['--rich-data', 'eval', '(rich_data, detail)']
    yield ['eval', 'get_at((1, 2), 9999999999999)']
    yield ['eval', 'get_at(get_at((to_sequence(null), 11), 0), 0)']
    yield ['eval', 'get_at(get_at((to_sequence(null), to_sequence(22)), 0), 0)']
    yield ['eval', 'get_at(to_sequence(null), 0)']
    yield ['eval', 'get_at(to_sequence(to_sequence(null)), 0)']
    yield ['eval', 'is_seq(to_sequence(null) + 1)']
    yield ['eval', 'to_boolean((0, 1) + 3)']
    yield ['eval', 'to_boolean((1, 2))']
    yield ['eval', 'to_boolean(0, 1)']
    yield ['eval', 'to_sequence(null) * 2']
    yield ['eval', 'to_sequence(null) + to_sequence(null)']


def accounts():
    yield 'account("No name")'
    yield 'account("A:" + "B")'
    yield 'account("账户:类别")'
    yield 'account("A::B")'
    yield 'account("A",12)'
    yield 'account(/Ghost/)'
    yield 'account(/.*/) ? 1 : 0'
    yield 'account(/^$/) ? 1 : 0'
    yield 'account(to_mask("^$")) ? 1 : 0'
    yield 'account(/a*/) ? 1 : 0'
    yield 'account("A") ? 1 : 0'
    yield 'account("A") or 3'
    yield 'not account("A")'
    yield 'to_boolean(account("A"))'
    yield 'to_boolean(account(/^$/))'
    yield 'account("A") == null'
    yield 'null != account(/^$/)'
    yield 'str(account("A"))'
    yield 'account(123)'
    yield 'account(true)'
    yield 'account(null)'
    yield 'account()'
    yield 'account("")'
    yield 'account(":child")'
    yield 'account("A"), account(/^$/)'
    yield 'account(account("x"))'
    yield 'x = account("Missing"); x ? 1 : 0'


def typed():
    for a,b in [('true','7'), ('"x"','7'), ('[2024/02/29]','7'), ('/foo/','7'),
                ('to_datetime("2024/06/06 03:04:05")','7'), ('to_int(5)','"bad"')]:
        for op in ('==','!=','<','>','<=','>='):
            yield a+' '+op+' '+b,1
            yield b+' '+op+' '+a,1
    for left,right in [('7','false'),('to_int(7)','"bad"'),('false','7'),('7','"bad"')]:
        for op in ('+','-','*','/'):
            yield left+' '+op+' '+right,1
    for name in ('int','to_int'):
        for value in ('-2','0','5','2147483648','4294967296'):
            yield name+'("'+value+'")',0
        for value in ('+1','1-2','1.25',' 5','9223372036854775808'):
            yield name+'("'+value+'")',1
    for name in ('round','truncate','floor','ceiling','unround','roundto_commodity'):
        for value in ('"abc"','[2024/02/29]','true'):
            yield name+'('+value+')',1
    for expr in ('to_int(2.5) * 3', 'to_int(3.5) + 5', 'int(1.5) == 2','int(5)/2','int(1)/3*3',
                 'int(1/3) + 1', 'to_int(7) + $3', 'to_int(2) * "3"', 'int(2) * 3 EUR',
                 'get_at((1, 2), int(1))','to_int(1) or 2', 'to_boolean(int(0))',
                 'inc(x)=x+1;inc(int(3))', 'int(2) * (1, 2)', 'to_int(1) + 2.5',
                 'to_sequence(int(3)) * 2', 'int(3) < 3.5', '(-int(2))'):
        yield expr, int(expr in ('to_int(2) * "3"', 'int(2) * (1, 2)'))



def syntax():
    for expr in (r'quantity(1 A\:B)', r'quantity(1 US\!)', r'quantity(1 U\.S\.)',
                 r'quantity(1 \!ABC)', '"1 . 2"', '12.30 EUR'):
        yield ["eval", expr], 0
    for expr in ('1 . x','5.1 . 3','true . xyz','1 .2','1. 2'):
        yield ["eval", expr], 1
    for key in ("--value-expr", "--account-value-expr", "--commodity-value-expr"):
        for val in ("(", "1 +", ""):
            yield ["eval", "1", key+"="+val], 1
            yield [key, val, "eval", "1"], 1
        yield ["eval", "1", key, "1/0"], 0
    yield ['eval', '23 +'], 1
    yield ['eval', '23 -'], 1
    yield ['eval', '23 *'], 1
    yield ['eval', '23 /'], 1
    yield ['eval', '23 div'], 1
    yield ['eval', '23 !='], 1
    yield ['eval', '23 =='], 1
    yield ['eval', '23 >'], 1
    yield ['eval', '23 <'], 1
    yield ['eval', '23 >='], 1
    yield ['eval', '23 <='], 1
    yield ['eval', '23 =~'], 1
    yield ['eval', '23 !~'], 1
    yield ['eval', '23 ==~'], 1
    yield ['eval', '23 or'], 1
    yield ['eval', '23 and'], 1
    yield ['eval', '23 ||'], 1
    yield ['eval', '23 &&'], 1
    yield ['eval', '23 &'], 1
    yield ['eval', '23 |'], 1
    yield ['eval', '23 ?'], 1
    yield ['eval', '23 if'], 1
    yield ['eval', '23 .'], 1
    yield ['eval', 'true or 2 *'], 1
    yield ['eval', 'false and (3 +)'], 1
    yield ['eval', '1 + * 3'], 1
    yield ['eval', '1 * +3'], 1
    yield ['eval', '1 + !'], 1
    yield ['eval', '1 + -'], 1
    yield ['eval', '1 not'], 1
    yield ['eval', 'not'], 1
    yield ['eval', '!'], 1
    yield ['eval', '1 if 0 else'], 1
    yield ['eval', '1 ? 8 :'], 1
    yield ['eval', '1 ? : 3'], 1
    yield ['eval', '1 or 1 and'], 1
    yield ['eval', '1+2 3'], 1
    yield ['eval', '(7 24)'], 1
    yield ['eval', '"中" + )'], 1
    yield ['eval', '(5 + 4'], 1
    yield ['eval', '2 )'], 1
    yield ['eval', '5 !=   '], 1
    yield ['eval', '2 / /xyz'], 1
    yield ['eval', '[2024/01/01'], 1
    yield ['eval', '"abc" =~ /foo\\'], 1
    yield ['eval', '1 div 2 + 1.2 or'], 1
    yield ['eval', '($2.50 >=)'], 1
    yield ['eval', '1and'], 1
    yield ['eval', '1\tand'], 1
    yield ['eval', '1 && 2 ||'], 1
    yield ['eval', '1 + (2 * 3) /'], 1
    yield ['eval', '3, 4 +'], 1
    yield ['eval', '1 ; 3 and'], 1
    yield ['eval', 'true ? 9 : 8 +'], 1
    yield ['eval', '"x " +"'], 1
    yield ['eval', '1 2   '], 1
    yield ['eval', '1 :'], 1
    yield ['eval', '2 ! 1'], 1
    yield ['eval', '1 + ?'], 1
    yield ['eval', '1 not false'], 1
    yield ['eval', '1 + (3 >= )'], 1
    yield ['eval', '1 + 3.2 and'], 1
    yield ['eval', '1 + 2 ? 3'], 1



def invocations():
    for argv, code in syntax():
        yield "syntax", argv, code
    for expr, code in typed():
        yield "types", ["eval", expr], code
    for expr in ('(int(2), 1) < (10, 2)', 'roundto((1.234, 2.345), int(1))',
                 'justify("x", int(5))', 'get_at((7, 8), int(1))'):
        yield "types", ["eval", expr], 0
    for expr in calls():
        yield "calls", ["eval", expr], 0
    for expr in errors():
        yield "errors", ["eval", expr], 1
    for argv, code in flags():
        yield "flags", argv, code
    for argv in options():
        yield "options", ["--now=2030/06/15", *argv], 0
    # eval runs before loading the journal. A missing -f is intentional.
    for expr in accounts():
        code = int(expr in ('account("")', 'account(":child")', 'account()', 'account(null)', 'str(account("A"))'))
        yield "scope", ["-f", "missing.dat", "eval", expr], code
    for expr in ('account("NoBook")', 'account(/.*/) ? 1 : 0'):
        yield "scope", ["eval", expr], 0


def invoke(executable, argv):
    p = subprocess.run([executable, "--args-only", "--columns=80", *argv],
                       input=b"", capture_output=True, timeout=5,
                       env={"PATH": "/usr/bin:/bin", "TZ": "America/Chicago", "LC_ALL": "C"})
    return [p.returncode, sha256(p.stdout).hexdigest(), sha256(p.stderr).hexdigest()]


def main(reference, candidate, out):
    rows = []
    for group, argv, expected in invocations():
        original = invoke(reference, argv)
        if original[0] != expected or (expected == 0 and original[2] != sha256(b"").hexdigest()):
            raise ValueError(("unexpected reference", argv, original))
        actual = invoke(candidate, argv)
        rows.append(dict(group=group, argv=argv, reference=original, candidate=actual, match=original == actual))
    if len(rows) != 602 or len({tuple(r["argv"]) for r in rows}) != len(rows):
        raise ValueError("incomplete or duplicate eval cases")
    print("matches", sum(row["match"] for row in rows), "/", len(rows), flush=True)
    out.write_text(json.dumps(rows, ensure_ascii=False, indent=2)+"\n")
    failed = [row["argv"] for row in rows if not row["match"]]
    if failed:
        raise ValueError(("eval call differences", failed[:12]))


if __name__ == "__main__":
    main(*(Path(path).resolve() for path in sys.argv[1:]))
