"""Run standalone Ledger session and signed-amount regressions with a pinned reference."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import sys

from ledger_call_checks import invoke, invocations


def file_bindings():
    for expr in (
        'f', 'f()', 'f(2)', 'f()=9;f()', 'f(x)=x;f(2)', 'f(x)=9;f(2)',
        'f_(x)=9;f_(2)', 'file(x)=9;file(2)', 'file_(x)=9;file_(2)',
        'f=9;f', 'f=x->9;f(2)', 'f(x)=9;(f)(2)', 'f(x)=9;f(2);file',
        'f(2);file=="2"', 'file("abc");options.f', 'options().file("hello");f_',
        'f(false);file', 'f(2);f(3);file_()', 'f(2);f=9;f', 'f(x)=9;use(y)=f(y);use(2)',
        'f(3);foo(x)=(f=x;f);foo(9);file',
    ):
        yield 'file', ['eval', expr], 0
    for expr in ('f(2, 3)', 'f(2, 1/0)', 'f(1/0)', 'f(2);file==2'):
        yield 'file-errors', ['eval', expr], 1
    for expr in ('f', 'file_', 'options.f', 'f=9;f', 'foo(f)=options.f;foo(9)', 'f("xyz");file()'):
        yield 'file-cli', ['-f', '-', 'eval', expr], 0
    for expr in (
        'F(x)=9;F(2)', 'File(x)=9;File(2)', 'foo(x)=9;foo(2)', 'abs(x)=9;abs(2)',
        'foo(f)=f;foo(9)', '(f->f)(7)', 'foo(f)=f(2);foo((x->9))',
        'foo(x)=(f=x;f);foo(9)', 'foo(x)=(f(a)=a+x;f(2));foo(9)',
    ):
        yield 'preserve', ['eval', expr], 0


def session_names():
    for expr in ('str(x)=9;str(2)', 'int(x)=9;int(2)', 'min(x,y)=9;min(2, 3)', 'max(x,y)=9;max(2, 3)'):
        yield 'session', ['eval', expr], 0
    yield 'session-error', ['eval', 'min(x)=9;min(2)'], 1


def option_inputs():
    for expression in (
        'f(true);file', 'f(null);file', 'f("hello");file', 'file(1);file_', 'f(f(1));f', 'f(2) == true',
        'file=1/0;file', 'f=missed;f', 'f(1,2);file', 'f(-2 USD);file', 'f($1.20);file', 'f(1/3);file',
        'f(1);f+"foo"', 'f(3);x=f;x', 'file("xyz");options.f_', 'options.file(3);options().f',
        'f(2);f("xyz");file()', 'f(true);f=="true"', 'f(0);f=="0"', 'f(false);f=="false"',
        'foo(f)=options.f;foo(9)', 'f(3);foo(f)=f;foo(9);file', 'f("a");f=3;f',
    ):
        yield "value", ["eval", expression], 0
    for expression in ('f((1, 2))', 'f(1, 2, 3)', 'file(missing)', 'options.f(3, 4)', 'options.f(1/0)',
                       '(f)(3, 4);file', 'f(2) == 1', 'int=99;int'):
        yield "error", ["eval", expression], 1
    for args in (["eval", "-f", "-", "f"], ["-f", "-", "-f", "other", "eval", "f"],
                 ["--file=abc", "eval", "file"], ["eval", "--", "-12"]):
        yield "cli", args, 0
    for value in ("-1 USD + missed", "-1 USD / 0", "-12", "-3.14", "-$2", "-", "- 1"):
        yield "cli-error", ["eval", value], 1


def session_core():
    for expr in (
        'account(a)=42;account("A")', 'lot_price(a)=42;lot_price(2)',
        'lot_date(a)=42;lot_date(2)', 'lot_tag(a)=42;lot_tag(2)',
        'int=42;int(2)', 'str=(x->9);str(true)', 'int(x)=9;int("07")',
        'min(x)=9;use(z)=min(2, 5);use(3)', '(max)(2, 5)',
    ):
        yield 'session-bind', ['eval', expr], 0
    for expr in ('int()=42;int()', 'str=42;str', 'account()=42;account()', 'min=42;min'):
        yield 'session-arity', ['eval', expr], 1
    for expr in ('use(int)=int;use(42)', 'use(str)=str(3);use((x->x+1))',
                 'use(x)=(min(a)=a+x;min(3));use(4)', 'use(max)=max(3);use((x->x+1))',
                 'use(account)=account;use(42)', 'use(x)=(lot_tag(a)=a+x;lot_tag(3));use(4)',
                 'use(lot_price)=lot_price;use(42)', 'use(lot_date)=lot_date(3);use((x->x+1))',
                 'to_int(x)=42;to_int(3)', 'to_string(x)=42;to_string(3)',
                 'Int(x)=42;Int(3)', 'Lot_price(x)=42;Lot_price(3)'):
        yield 'session-shadow', ['eval', expr], 0
    for expr in ('f == ""', 'file() == null', 'options.file ? 1 : 0', 'f + "x"',
                 'f(null)', 'f("")', 'file("old");f(null);file', 'file("old");f("");file == ""',
                 'options.file("");options.f', 'f(null);file() == null', 'file("x");file();file'):
        yield 'file-empty', ['eval', expr], 0
    for expr in ('file(null);file', 'file("");file', 'options.file(null);f_'):
        yield 'file-clear', ['-f', '-', 'eval', expr], 0


def session_edges():
    for expr in ('use(int)=options.int(2);use(42)', 'options.str(true)', 'options.min(2, 5)',
                 'options.account("A")', 'int(2, 1/0)', 'str(true, 1/0)', 'min(2, 5, 1/0)',
                 'max(2, 5, 1/0)', 'account("A", 1/0)', 'lot_tag(2, 1/0)',
                 'min(null, 8)', 'min(8, null)', 'max(null, 8)', 'max(8, null)',
                 'file("hello");alias=file;file("world");alias', 'other=int;1', 'int=1/0;int(4)'):
        yield 'session-edge', ['eval', expr], 0
    for expr in ('other=int;other(2)', 'str(x)=9;other=str;other(true)', 'f(null) == ""',
                 'file("hello");alias=file;alias("world");file'):
        yield 'alias-error', ['eval', expr], 1
    for name in ('lot_price', 'lot_date', 'lot_tag'):
        yield 'lot-annotated', ['eval', name+'({10 AAPL {$150.00} [2024/01/15] (lot1)})'], 0
        yield 'lot-implicit', ['eval', 'amount=2;'+name+'()'], 0
        yield 'lot-no-amount', ['eval', name+'()'], 1


def amount_inputs():
    # The two leading -1 argv cases are already covered in option_inputs.
    for value in ("1 USD", "-1 USD", "(-1 USD)", "($-2)", "(-$2)", "((-1.23 USD))", "(-1)",
                  "1 USD + 2 EUR", "1 USD - 2 EUR", "1 USD + 2 EUR + 3 GBP", "1 USD + (-1 EUR)",
                  "to_balance(1 USD + 2 EUR)"):
        for style in ("red", "bold blue"):
            yield "amount-color", ["eval", f'ansify_if({value}, "{style}")'], 0
        for pattern in ("{} + missed", "abs({}) + missed", "1/0 + {}", "{} / 0"):
            expr = pattern.format(value)
            if not expr.startswith("-1"):
                yield "amount-trace", ["eval", expr], 1
    for value in ("$-2", "$ -2", "$-2.50", "$ - 2", "€-2.50", "USD-2", "USD -2", "USD - 2",
                  "ABC-123", "-$2", "-$2.50", "-2 USD", "-2", "1 USD - 3 USD", "$2 - $3"):
        for pattern in ("({})", "abs({})", "({})*3"):
            yield "amount-parse", ["eval", pattern.format(value)], int(value in ("$ - 2", "USD - 2"))
        for pattern in ("({}) + missed", "({}) / 0", "1/0 + ({})"):
            expr = pattern.format(value)
            if value not in ("$-2", "-$2"):
                yield "amount-error", ["eval", expr], 1


def amount_controls():
    for x in ('1/0 + USD-2', '(USD-2*3)/0', '(1 + USD-2)/0', '(2*USD-2)/0',
              '($-2.50*3-4)/0', '1/0 + ($-2+$-3)', '1/0 + ($-2 div 2)',
              '1/0 + (false ? 2 : USD-2)', 'x=5;x-2+missed', '1/0 + (USD-2.50 == 1)',
              'foo(x)=x;foo(€-2/0)', 'foo(x)=x;foo($-2.50/0)', 'foo(x)=x;foo("US D"-2/0)',
              '1/0 + (USD-2.12345678912345)', '1/0 + ($-1,000.00)', '1/0 + (USD-0002.0)',
              '($-.5)/0', '($-0.00)/0', '($    -2)/0', '("USD"-2)/0'):
        yield 'trace', x
    for x in ('$ - 2', '$- 2', '1 + ($- 2)', '1 +  (   $ - 2 )', '1/0 + ($ - 2.50)',
              'false && ($ - 3)', 'true ? 1 : $ - 2', '€-2 + ($ - 2)'):
        yield 'syntax', x
    for x in ('($2-$1)/0', '($2 -3)/0', '(1 USD-2)/0', '(1-2)/0', '(abs(1)-2)/0',
              '1/0 + (true-2)', '1/0 + (false-2)', '1/0 + (6*-2)', '1/0 + (6+-2)',
              '1/0 + (6--2)', '1/0 + ([2026/01/01]-2)', '1/0 + ((a)-2)', '1/0 + (a2-2)',
              '1/0 + (2-1.50)', '2$ - 2', '2 $ - 2', '($10 - 2)',
              'abs(2 $ - 2 USD)', '"$ - 2"', '"$-2"', '"s" =~ /[$ - 2]/', 'x=5;x-2', 'x=5;x - 2'):
        yield 'control', x


def cli_cases():
    for value in ('-f=-', '-f-', '-3==7', '-3=7', '-f=foo', '-1=2'):
        yield 'short-option', ['eval', value, 'f'], 1
    for args in (['--file=-', 'f'], ['--', '-3==7'], ['-f', '--', 'f'], ['--', '-2 USD']):
        yield 'literal-arg', ['eval', *args], 0


def lot_inputs():
    amount = '{10 AAPL {$150.00} [2024/01/15] (lot1)}'
    for name in ('lot_price', 'lot_date', 'lot_tag'):
        for expr in (
            name+'({10 AAPL})', 'v='+amount+';'+name+'(v)',
            'amount='+amount+';'+name+'()', 'amount='+amount+';'+name,
            'get(amount)='+name+'();get('+amount+')', 'get(x)='+name+'(x);get('+amount+')',
        ):
            yield 'lot-transfer', ['eval', expr], 0
        for expr in (name, 'v=1;'+name+'()'):
            yield 'lot-scope-error', ['eval', expr], 1
    for expr in (
        'lot_price({10 AAPL {{20 USD}}})', 'lot_price({10 AAPL {=2 USD}})',
        'lot_price({10 AAPL{$150.00}})', 'lot_price({10 AAPL {$1.25}})',
        'lot_price({10 AAPL {$2}})+$3', 'lot_price({1 AAPL {2.50 USD}})+1.00 USD',
        'lot_date({10 AAPL [2024-01-02]})', 'lot_date({1 X [2024/04/02]}) == [2024/04/02]',
        'lot_tag({10 AAPL (hello world)})', 'lot_tag({10 AAPL (hello)})+"!"',
        'lot_date({10 AAPL (x [2024/01/15])})', 'lot_tag({10 AAPL (x [2024/01/15])})',
    ):
        yield 'lot-fields', ['eval', expr], 0


def binding_checks():
    for expr in (
        'f="";x=f;foo(f)=x+"hi";foo("hi")',
        'x=f;foo(f)=x;foo(7)',
        'f(2);a=f;foo(f)=(b=a;b+f);foo(7)',
        'f(2);alias=f;f(4);foo(f)=alias;foo(7)',
        'f(2);foo(f)=(alias=f;alias);foo(7)',
        'f(2);foo(x)=(a=f;f=9;a);foo(1)',
    ):
        yield 'session-alias', ['eval', expr], 0
    yield 'session-alias', ['eval', 'alias=int;foo(int)=alias;foo(9)'], 1
    for expr in (
        'f(2);foo(f)=options.f(f);foo(7);f',
        'f(2);foo(f)=options.f(str(f));foo(7);f',
        'x=2;foo(x)=options.f(x);foo(7);file',
        'x=2;foo(x)=options.str(x)+str(x);foo(7)',
        'foo(x)=options.f(x);foo(7);file',
        'x=2;bar(x)=x;foo(x)=options.f(bar(3));foo(7);file',
        'foo(int)=options.str(int(2));foo((x->9))',
        'foo(abs)=options.str(abs(2));foo((x->9))',
        'foo(f)=file(f);foo(7);file',
    ):
        yield 'session-member', ['eval', expr], 0
    for expr in (
        'f($2.00/3);file', 'f(1 USD/3);file', 'f(/abc/);file',
        'f(0 USD);file', 'f(to_balance(0));file', 'f(to_sequence(true));file',
    ):
        yield 'file-cast', ['eval', expr], 0
    for expr in ('f(options);file', 'options.f(options)', 'f((x->x));file'):
        yield 'file-cast', ['eval', expr], 1
    for expr in ('null == f()', 'f("");null != file', 'f("") == true', 'null == ""', '"" != null', 'null == null'):
        yield 'file-null', ['eval', expr], 0


def lot_prefix_inputs():
    # A prefixed commodity and its lot must survive parameter/variable binding.
    for field in ("lot_price", "lot_date", "lot_tag"):
        for expression in (
            field+"({$10 {2 USD}})",
            field+"({$10 {{20 USD}} [2024/02/03] (batch)})",
            field+"({USD10 {2 CAD} [2024-04-05] (héllo)})",
            field+"({$10{2 USD}})",
            "v={$10 {2 USD} [2024/01/15] (x)};"+field+"(v)",
            "amount={$10 {2 USD} [2024/01/15] (x)};"+field,
        ):
            yield "lot-prefix", ["eval", expression], 0
        # The two error frames differ even when the function body is folded.
        yield "lot-bare", ["eval", "get(x)="+field+";get(2)"], 1
        yield "lot-bare", ["eval", "get(x)="+field+"();get(2)"], 1
    for expression in (
        'lot_tag({1 "X (quote)"})', 'lot_tag({1 "X (quote)" (real)})',
        'lot_tag({"X (quote)"1 (real)})', 'lot_tag({1 "X (quote)"}) == "quote"',
        '{$10 {2 USD}}', '{10 X {2 USD}}', 'commodity({$10 {2 USD}})', 'quantity({$10 {2 USD}})',
    ):
        yield "lot-commodity", ["eval", expression], 0


def grouped():
    # The comma in 0,2 belongs to a decimal. A spaced comma separates lazy arguments.
    for name in ('lot_price', 'lot_date', 'lot_tag'):
        for value in ('(1, 2)', '(2 USD, 3 EUR)', '(({10 USD {2 EUR} [2024/02/03] (hello)}, 1/0))',
                      '({2 USD (hello)}, 1/0)', '(2, missed)', '(2, print(3))', '((2 USD))', '(1/0,2)', '(missing,2)'):
            yield 'grouped-lot', name+'('+value+')'
        for expr in ['x=2;'+name+'(x)', 'get(amount)=options.'+name+';get(2)',
                     'amount=2;options.'+name, 'amount=2;options.'+name+'()', 'get(amount)=options.'+name+'();get(2)']:
            yield 'scope-lot', expr
    for name in ('str', 'int', 'account'):
        for arg in ('(1, 2)', '(2, 1/0)', '(2 USD, 3 EUR)', '(2, print(3))', '(missing,2)'):
            yield 'grouped-other', name+'('+arg+')'
    for expr in ['lot_tag({1 "X }" (hi)})', 'lot_tag({1 "X {" (hi)})',
                 'lot_tag({1 "X } Y" (real)})', 'lot_tag({1 "X (tag)" (hi)})', 'lot_tag({10 AAPL (x)})']:
        yield 'quoted', expr


def pairs():
    # Argument order affects both the result and the error frame.
    cases = (
        (1, ('1, false', 'true, 1', '"x", 1', '1, "x"')),
        (0, ('"a", "b"', 'true, false', 'null, 1', '1, null', '1, 2', '1, 1', '2, 1',
             '3 USD, 2 USD', '2 USD, 3 EUR', '2 EUR, 3 USD', '4 USD, 1 EUR', '2 USD, 2 EUR')),
        (1, ('1, true, 1/0', '1, false, print(3)')),
        (0, ('1, 2, 1/0', '1, 2, print(3)')),
        (1, ('1, [2024/01/02]', '[2024/01/02], 1', 'true, "a"')),
        (0, ('1/3, 2/5', 'int(2), 3')),
        (1, ('int(1), true', '2 USD, false', 'true, 2 EUR')),
        (0, ('(2, 3)',)),
        (1, ('(1, false)', '(true, 1)')),
        (0, ('print(1), print(2)',)),
        (1, ('1, /aa/', '/aa/, 1')),
    )
    for name in ('min', 'max'):
        for status, arguments in cases:
            for pair in arguments:
                yield f'{name}({pair})', status


def orderings():
    for left, right in (("2 USD", "3 EUR"), ("3 EUR", "2 USD"), ("1 GBP", "100 USD"),
                       ("2 USD", "3 USD"), ("2 USD", "1"), ("2 USD", "10"), ("2", "3 USD"),
                       ("-1 USD", "-2 EUR"), ("$1", "2 EUR")):
        for op in ("<", ">", "<=", ">="):
            yield "("+left+") "+op+" ("+right+")"
    for name in ("min", "max"):
        for xy in ("2 USD, 10", "2 USD, int(10)", "10, 2 USD", "1 USD, 10 GBP", "1 GBP, 10 USD",
                   "$1, 2 EUR", "1, 1.00", "1.00, 1", "1 USD, 1", "1, 1 USD"):
            yield name+"("+xy+")"


def file_text_checks():
    for expr in (
        'f("a");x=f+"b";f("c");x',
        'f("a");x=f+"b";print(x);f("c");x',
        'f("a");x=f+"b";f("c");print(x);f("d");x',
        'f("a");x=file()+"b";f("c");x',
        'f("a");x=options.file+"b";f("c");x',
        'f("a");x=options().file_()+"b";f("c");x',
        'f("a");x=(f+"b");f("c");x',
        'f("a");x="b"+f+"d";f("c");x',
        'f("a");x=f+file_;f("c");x',
        'f("a");x=f+"b";foo(f)=x;f("c");foo("d")',
        'f("a");x=f+"b";y=x;x=7;f("c");y',
        'x="f+"+file;f("中");x',
        'x="["+file()+"]";f(null);x',
        'x=file();file("abc");x',
        'x=options.file;file("abc");x',
    ):
        yield 'file-text', ['eval', expr], 0
    for expr in (
        'a="a";x=a+"b";a="c";x',
        'f("a");foo(f)=(x=f+"b";x);foo("c")',
        'x="f"+"b";f("c");x',
        'f("a");x=f+"b";x="new";f("c");x',
        'x=f("a");x;file',
        'f("a");x=f+"b";print(x);file("hello");print(x)',
    ):
        yield 'file-text-control', ['eval', expr], 0


def lot_string_inputs():
    full='{10 AAPL {$150.00} [2024/01/15] (lot1)}'
    for expr in (
        'str({1 X (hi)})', 'str('+full+')', 'to_string('+full+')',
        'v='+full+';str(v)', 'fn(x)=str(x);fn('+full+')', 'str({$10 {2 USD}})',
        'str({10 AAPL (lot) [2024-4-5] {=2.50 USD}})', 'str({10 X {{=25 USD}}})',
        'str({3 AAPL {{1 USD}}})', 'str({1 X [2024.04.03]})', 'str({1 X {$1.25}})',
        'str({1 X {=0 USD}})', 'str({0 X (hi)})', 'str({1 X ()})', 'str({1 X (中文)})',
        'str({1 X (x [2024/01/15])})', 'str({1 X (hi)})=="X1 (hi)"',
        'str({1 X (hi)})=="X1"', 'str({1 X (hi)} * 2)', 'str({3 X {{1 USD}}} * 2)',
        'lot_price({3 X {{1 USD}}} * 2)', '1.00 USD;str({10 X {2.5 USD}})',
        '1.00 USD;str({1 X {2.345 USD}})', '1.00 USD;lot_price({1 X {2.345 USD}})*100',
        'v={1 X {2.345 USD}};1.00 USD;str(v)', 'str({1 X {$-1.20}})', '"x"+'+full,
        'str(strip('+full+'))', 'str(scrub('+full+'))', 'lot_tag(strip('+full+'))',
        'str(commodity('+full+'))', 'str(quantity('+full+'))', full,
    ):
        yield 'lot-string', ['eval', expr], 0
    for opt in ('--lots', '--lot-prices', '--lot-tags', '--lot-dates', '--lot-notes'):
        for expr in (full, 'str('+full+')'):
            yield 'lot-view', [opt, 'eval', expr], 0
    for options in (['--lots'], ['--lot-prices'], ['--lot-tags', '--lot-dates']):
        for expr in ('str(strip('+full+'))', 'str(scrub('+full+'))', 'lot_tag(strip('+full+'))'):
            yield 'lot-strip', [*options, 'eval', expr], 0


def nested_checks():
    # Compare every element, including same-type leaves beyond numbers.
    for left, right in (
        ('1 USD, 2 USD', '3 USD, 4 USD'), ('false, false', 'true, true'),
        ('[2024/01/02], [2024/01/03]', '[2024/02/01], [2024/03/01]'),
        ('2 USD, 2 USD', '3 EUR, 3 EUR'), ('3, 4', '2, 6'), ('1, 3', '1, 5'),
        ('1, 3', '2, 4'), ('1, 3', '1, 3'), ('1, 2', '3, 4, 5'), ('3, 4, 5', '1, 2'),
    ):
        for name in ('min', 'max'):
            yield 'sequence-order', ['eval', f'{name}(({left}), ({right}))'], 0
    # Vary lot metadata independently of the quantity.
    for left, right in (
        ('1 X (z)', '2 X (a)'), ('1 X {2 USD}', '2 X {1 USD}'), ('1 X {10 USD}', '2 X {2 USD}'),
        ('2 X', '1 X (a)'), ('2 X (a)', '1 X (a)'), ('1 X [2024/02/02]', '2 X [2024/01/01]'),
        ('1 X {1 USD}', '2 X {2 EUR}'), ('1 X {=1 USD}', '2 X {1 USD}'),
        ('2 X {1 USD}', '1 X {=1 USD}'), ('1 X (abc)', '2 X [2024/01/01]'),
    ):
        for op in ('<', '>'):
            yield 'lot-order', ['eval', '{'+left+'} '+op+' {'+right+'}'], 0
    for name in ('lot_tag', 'lot_price', 'lot_date'):
        for expr in (
            'amount={2 A {4 USD} [2024/01/01] (hi)};alias='+name+';alias',
            'alias='+name+';amount={2 A (hi)};alias', 'amount=2;alias='+name+';alias',
        ):
            yield 'lot-alias', ['eval', expr], 0
    for name in ('lot_tag', 'lot_price', 'lot_date'):
        yield 'lot-alias', ['eval', 'alias='+name+';alias'], 1
    for value in ('{1 X (hi)}', '{10 AAPL {$150.00} [2024/01/15] (lot1)}',
                  '{2 A {1 USD}}', '{2 Z [2024/03/04] (z)}'):
        for expr in ('str(to_balance({}))', 'str({} + 2 USD)', 'str(2 USD + {})',
                     'to_balance({})', 'to_balance({})+2 USD'):
            yield 'balance-lot', ['eval', expr.format(value)], 0
    for expr in (
        'str({1 X (a {2 USD})})', 'lot_tag({1 X (a {2 USD})})', 'str(to_balance(0))',
        'str(1 USD + 2 EUR)', 'str(1 USD + 0 EUR)', 'str(1 USD - 1 USD)',
        'str(to_balance(1 USD))', 'str({1 X (aa)} + {2 X (bb)})',
    ):
        yield 'balance-lot', ['eval', expr], 0
    for value in ('{1 X (hi)}', '{10 AAPL {$150.00} [2024/01/15] (lot1)}',
                  '{2 A {1 USD}}', '{2 Z [2024/03/04] (z)}'):
        for expr in ('{}+"x"', 'lot_tag({})+missing'):
            yield 'balance-lot', ['eval', expr.format(value)], 1


def rendered_lots():
    for value in (
        '1.123456789123 X (hi)', '1 X {1.123456789123 USD}', '1 X {2 USD}', '2 A (hi)',
        '1 X {=2 USD} [2024/02/03] (ab)', '1 A [2024-2-5]', '0.25 A (hi)', '1 USD',
        '1 X {{2 USD}}', '1 X {10 USD}',
    ):
        # Rendering a skipped operand must retain the error from the left.
        for prefix in ('1/0 + ', 'missing + '):
            yield 'lot-trace', ['eval', prefix+'{'+value+'}'], 1
    for a, b in (
        ('1 X {2 USD}', '1 X {10 USD}'), ('1 X {1 USD}', '1 X {=1 USD}'),
        ('1 X {10 EUR}', '2 X {2 USD}'), ('1 X (z)', '1 X (a)'), ('1 X [2024/01/01]', '1 X (a)'),
    ):
        for x, y in ((a, b), (b, a)):
            yield 'balance-order', ['eval', 'str({'+x+'} + {'+y+'})'], 0
    for raw in (
        'X1.123456789123 (hi)', 'X1000000000000 (hi)', 'X1 {USD1.123456789123}',
        '1 X {$150.00} [2024/01/15] (lot1)', '0 X (zero)', '-2 X {3 USD}',
        '1 X {=2.50 USD}', '1 X {2 USD} (ok)',
    ):
        yield 'expression-display', ['eval', 'x->{'+raw+'}'], 0
        yield 'expression-display', ['eval', 'missing + {'+raw+'}'], 1


def checks():
    yield from nested_checks()
    yield from file_text_checks()
    yield from lot_string_inputs()
    yield from lot_prefix_inputs()
    for group, expr in grouped():
        fail = 'missing' in expr or expr.startswith("get(amount)=options.")
        yield group, ['eval', expr], int(fail)
    for expr, status in pairs():
        yield 'argument-type', ['eval', expr], status
    for expr in orderings():
        yield 'ordered-amount', ['eval', expr], 0
    yield from cli_cases()
    yield from lot_inputs()
    yield from binding_checks()
    for value in ('-f=-', '-f-', '-f=foo', '-f', '-fX', '-f=', '-f--'):
        yield 'cli-missing', ['eval', value], 1
    yield from file_bindings()
    yield from session_names()
    yield from option_inputs()
    yield from session_core()
    yield from session_edges()
    yield from amount_inputs()
    for group, expr in amount_controls():
        yield group, ["eval", expr], int(group != "control" or "/0" in expr)
    yield from rendered_lots()
    for expr in (
        'str(3 + {1 X (a)})', 'str({1 X (a)} + 3)', 'str(3 + {2 X {10 EUR}} + {1 X {2 EUR}})',
        'str({1 X (a)} + 2 EUR)', 'str({2 X {1 USD}}+{1 X {=1 USD}})',
    ):
        yield 'balance-quantity', ['eval', expr], 0
    for raw in (
        '10 X {{20 USD}}', '2 X {{=10 USD}}', '3 X {{1 USD}}', '10 X {{20.50 USD}}', '-2 X {{10 USD}}',
        '.25 X (a)', '0002 X (a)', '1,000 X (a)', '1 "USD" (a)', 'X-0.00 (hi)', '1 "X-Y" (a)',
        'X1.00000000000000001 (hi)', 'X12345678912345678912345678 (hi)',
    ):
        yield 'lot-quantity', ['eval', 'x->{'+raw+'}'], 0
    # Digits and hyphens inside quoted commodity names are not quantities.
    for name in ('"X-Y"', '"A1"', '"A 3"', '"2"', '"A.1"'):
        for value in ('1 '+name+' {{2 USD}}', '2 '+name+' {{=10 USD}}', '2 DEF {{10 '+name+'}}'):
            yield 'quoted-price', ['eval', 'x->{'+value+'}'], 0


def check(reference, candidate, output):
    old = {tuple(args) for _, args, _ in invocations()}
    rows = []
    for group, args, status in checks():
        ref = invoke(reference, args)
        if ref[0] != status or (status == 0 and ref[2] != sha256(b"").hexdigest()):
            raise ValueError(("upstream result", args, ref))
        actual = invoke(candidate, args)
        rows.append(dict(group=group, argv=args, reference=ref, candidate=actual, match=ref == actual))
    output.write_text(json.dumps(rows, indent=2)+"\n")
    keys = {tuple(row["argv"]) for row in rows}
    bad = [row for row in rows if not row["match"]]
    print("Ledger session", len(rows)-len(bad), "/", len(rows), Counter(row["group"] for row in bad))
    if len(keys) != len(rows) or len(rows) != 903 or keys & old:
        raise ValueError(("unexpected inputs", len(keys), len(rows), keys & old))
    baseline = [[row["argv"], row["reference"]] for row in rows]
    digest = sha256(json.dumps(baseline, ensure_ascii=False, separators=(",", ":")).encode()).hexdigest()
    if digest != "30cc3196f06a6c557c2731905fcd8c7ece8516a46c7782c102caa0e15e2b8755":
        raise ValueError(("upstream results changed", digest))
    return int(bool(bad))


if __name__ == "__main__":
    sys.exit(check(*(Path(p).resolve() for p in sys.argv[1:])))
