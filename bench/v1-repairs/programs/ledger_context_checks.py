"""Differential checks for eval paths, nested arguments and session state."""
from collections import Counter
import json
from pathlib import Path
import sys

from ledger_call_checks import invoke


def failures():
    for leaf in ('missed','1/0'):
        for pattern in ('false ? {e} : {e}', 'true ? {e} : {e}', '1, ({e}), 3', '0 or {e}', '1 and {e}',
                        '2 + 3 * {e}', '2 + (3 * ({e}))','1 + (2 + ({e})) + 3', 'x=3; {e}',
                        '({e}) if true else 1', 'false or ({e})', '2 if false else {e}',
                        'abs({e})','abs(abs({e}))', 'abs({e})+7', 'roundto({e}, 2)','roundto(2, {e})',
                        'inc(x)=x+1;inc({e})', 'add(x,y)=x+y;add(2, {e})','foo(x)={e};foo(1)',
                        '(x -> {e})(4)', '1; 2; {e}', '1, 2, {e}', '(1, 2); {e}', '1; ({e}, 2)',
                        '({e}); ({e})','({e}), ({e})','1; (2; {e})','!({e})','"中文" + {e}',
                        '"bad" =~ ({e})'):
            yield pattern.format(e=leaf)
    yield from ('1 != missing','5 <= missing','not missed','missing if true','missing.foo',
                '1 + bad.func','noname(1, 2)','noname(1/0)','1.00 + missed','1 && missed',
                '1; missed; z','unknown_a if true','0.50 + missing','foo(x)=x / 0;foo(1)',
                'missing != missing','2 + 3 + missed','justify("abc", 10, 0, missing, 0)',
                'justify("abc", 10, 0, missing, missing)','justify(missing, 10, 0, 0, 1)',
                'justify("abc", 10, 0, 1, missing)','(a, b -> a/0)(1, 2)',
                'max(1/0, 2)', 'min(1, missing)', 'false ? missing : 4 + missing')


def expressions():
    for expr in failures():
        yield "trace", ["eval", expr]
    for expr in (
        '$.50', 'abs($.50)', '£.25 + £1.00', 'USD.50', '1 USD.B', 'true + -1 USD', 'true + -$1.50',
        'true + -1,3', 'true + -$.50', 'true + -2 EUR', 'true + -USD.50', 'true + -USD1.00',
        'true + -1.50 USD', 'true + -(1+2)', 'true + -true', 'true + -0 USD', 'true + -$0', 'true + -1,234',
        '$ .50', 'USD .50', '£ .25', '1  .2', '1 USD .2', '1 USD.50', '1 USD .25', '1 + £.50', 'true .1',
        'false.2', '"S&P500".25', '"U2".20', '"U)".50', '"BTC1".50 + "BTC1".25', '1 "U2".5',
    ):
        yield "currency", ["eval", expr]
    yield "currency", ["eval", "--", "-$.50"]
    for expr in (
        'unused(1 / 0)', 'unused(another_name)', 'unused()', 'not_a_name', 'iFoo', 'Vanilla', 'i(1)',
        'V(another_name)', 'A=2;A+4', 'i(x)=x+1;i(1)', 'square(g)=g*g;square(3)', 'inc(A)=A+1;inc(4)',
        'val_test = 12; val_test', 'green', 'd', 'flat', 'only_', 'reverse', 'plot_amount',
        'ignore_assertions', 'plot_total', 'roundto(1)', 'roundto(null)', 'roundto(true)', 'roundto("abc")',
        'roundto($3.40)', 'roundto()', 'to_int()', 'unrounded()', 'unround(null)', 'abs()', 'max(3)',
        'to_int(8)', 'unround(1)', 'roundto(2.345, 2)', 'roundto((1, 2))', 'max((1, 2))', 'percent((1, 2))',
        'x=y; y=x; x', 'x=y;y=z;z=x;z(8)', 'x=y; y=5; x', 'x=y; y=x; 2', 'x=y;y=z;z=9;x',
        'x = y; y(z)=z; x(8)', 'x=x; x', 'rr = n -> rr(n+1); rr(1)', 'x=2;y=x;x=4;y',
        'step(a)=(s=s+a;s);step(1);step(2)',
    ):
        yield "names", ["eval", expr]
    for expr in (
        '[1999/3/4UTC]', '[11.04zzz]', '[2024-01-01foo]', '[SomeThing_2]', '[bogus123]', '[2000-02-29]',
        '[today]', '[last month]', '[tomorrow]', '[Feb 2021]', '[tuesday]', '[01/01]', '[2019/1/1]',
        '[1 year ago]', 'true || [NoSuch_Day]', 'true || [2022-03-02abc]', '"[not_a_date]"', '[]',
        '[2024/12/01] + 1', '[2024/3/31] - [2024/3/30]', 'ansify_if(1/0, "oops")',
        'ansify_if("x", "red violet")', 'ansify_if("x", 256)', 'ansify_if("x", "#123xyz")',
        'ansify_if("x", "blue")', 'ansify_if("x", 255)', 'ansify_if("x", "bad" if 0)',
        'ansify_if("x", true)', 'ansify_if("x", "bold #abc123")', 'ansify_if("x", "")',
        'to_balance($0) + "x"', 'to_balance(4) - "z"', 'to_balance(1 USD) + "foo"', 'to_balance($1.50)',
        'to_balance($0)', 'to_balance(3) + 1', 'to_balance(2) == 2', 'to_balance($2) == $2',
        'commodity(to_balance($2))', 'quantity(to_balance($2))', 'to_balance($5) * 2',
        'to_balance($3.50) / 0', 'to_balance($5) + $5', 'to_balance(1 USD) + 2 EUR',
        'str(to_balance($4.55))', 'top_amount(to_balance($9))', '(1, "a") < 2', '(3, "a") < 2',
        '("a", 2) <= 3', '(1, "a") >= 2', '0 > ("z", 1)', '(1, "b") < (2, 3)', '(1, 2) < (2, 3)',
        '(1, ("b", 2)) < (2, (3, 3))', '(1, 2, 3) < (4, 5)', '(1, 2) < (2, 1)', '(1, 2) == (1, 2)',
        '(1, 2) < 5', '("foo", "bar") < "zag"', '("z", 1) == 0', '("a", 2) == (1, 2)',
        'roundto_commodity(($1.25, "x"))', 'rounded((1, (2, "oops")))', 'rounded((2, false))',
        'rounded((1, null))', 'rounded((1, (2, 3)))', 'rounded(($1.20, 2))', 'rounded($1.00 / 3) * 3',
        'roundto_commodity($1.00 / 3) * 3', 'roundto((1.5, "hi"), 0)', 'roundto((1.5, (2, "hi")), 0)',
        'roundto_commodity((1, 2))', 'rounded(to_sequence("bad"))',
    ):
        yield "variants", ["eval", expr]
    for expr in (
        'ansify_if(1/0, "red")', 'ansify_if("a", 1/0)', 'ansify_if("a", "bad", 4)',
        'ansify_if("a", "bad" if true)', 'ansify_if("a", "red", 1/0)', "ansify_if('b', 'wrong')",
        'ansify_if("a", "blue 7")', 'ansify_if("a", 0)', 'ansify_if("a", "bad" if false else "green")',
        'to_balance(12) == 12', 'to_balance($1.20) + 1 USD', 'to_balance($1.20) / 2', 'to_balance(1) - 2',
        'to_balance($1.20) + $1.20', 'to_balance($5) + 1', 'to_balance($2.5) == $2.5',
        'str(to_balance($0.00))', '[2024/01/05X]', '[12/15FOO]', '[UNKNOWN_3]', 'true || [WRONG_DATE]',
        'false and [2024.12.01Z]', '([bad])', '([2020-02-29])', 'true ? 1 : [2024/09/30x]',
        '1 + [2024/08/30x]', '1 + [bad]', '("a", 1) > to_int(0)', '(1, (2, "z")) >= 3',
        'rounded(("a", 1, "b"))', 'roundto_commodity((1, "x", "y"))', 'rounded(("q", (1, 2)))',
        'roundto_commodity((1, (2, "b")))', '(0, "z") > 1', '0 < (1, "z")', '1 > ("b", "c")',
    ):
        yield "extra", ["eval", expr]
    for expr in (
        'int(to_balance($2.8))', 'to_int(to_balance($2.8))', 'commodity(to_balance($2.8))',
        'quantity(to_balance($2.8))', 'clear_commodity(to_balance($2.8))', 'to_amount(to_balance($2.8))',
        'truncate(to_balance($2.8))', 'truncated(to_balance($2.8))', 'floor(to_balance($2.8))',
        'round(to_balance($2.8))', 'abs(to_balance($2.8))', 'ceiling(to_balance($2.8))',
        'str(to_balance($2.8))', 'to_boolean(to_balance($2.8))', 'is_seq(to_balance($2.8))',
        'unround(to_balance($2.8))', 'to_date(to_balance($2.8))', 'to_string(to_balance($2.8))',
        'to_datetime(to_balance($2.8))', 'percent(to_balance($2), 1)', 'to_amount(to_balance(0))',
        'quantity(to_balance($0))', 'commodity(to_balance($0))', 'int(to_balance(0))',
        'top_amount(to_balance(0))', 'to_balance(0) + "str"', 'to_balance(2.5) - "x"',
        'to_balance($1.25) + "x"',
    ):
        yield "consumer", ["eval", expr]
    for expr in (
        'print("abc")', 'print(1, 2, 3)', 'print(1, missing)', 'print(1, 2, missing)', 'print((1, 2))',
        'print(true, false, null, $1, -3, "x")', 'print()', 'print(1);print(2)', 'print("中", print("文"))',
        'print(0) | print(1)', 'abs(2, missing)', '1 + -2 + missing', 'abs(roundto(1))',
        'add(x)=x;add(-1, 1)', '(-1)/0', 'abs(-1)+true', 'true + -2', 'true + -0',
        'truncated(to_balance($1.95)) + $1.00', 'truncated(to_balance($1.95)) + "a"',
        'truncated(to_balance($2.00)) * 2', 'truncated(to_balance($2.00)) / 2',
        'truncated(to_balance($0.00))', 'str(to_balance($1) + to_balance($-1))',
        'str(to_balance($0) + to_balance($0))', '[2024/3/31] + [2024/3/30]', 'now - now',
        'true + [2024/2/1]',
    ):
        yield "effects", ["eval", expr]
    for account in ('"账户"', '"Ab" + "Cd"', '1+2'):
        yield "account", ["eval", "--display-account", account, "display_account"]
    first = "set_commodity_price(1 XYZ, [2024/04/01], $130); "
    later = "set_commodity_price(1 XYZ, [2024/04/03], $120); "
    other = "set_commodity_price(1 ABC, [2024/04/02], $5); "
    for prefix in (first, later+first, first+later, first+other, first+first.replace("$130", "$12")):
        for day in (1, 2, 4):
            yield "prices", ["eval", prefix+f"commodity_price(1 XYZ, [2024/04/0{day}])"]
    for quote in ("00", "$200", "3.50"):
        put = f"set_commodity_price(1 AAPL, today, {quote})"
        yield "prices", ["eval", put]
        yield "prices", ["eval", put+"; commodity_price(1 AAPL, today)"]
    for query in ("1 XYZ, [2023/01/01]", "1 ABC, today", "1 XYZ"):
        yield "prices", ["eval", first+"commodity_price("+query+")"]
    for width in (-1, 0, 1, 3, 8):
        for align in ("true", "false"):
            for color in ("true", "false"):
                yield "justify", ["eval", f"justify((-31, $-2.15, 9), {width}, -1, {align}, {color})"]
    for seq in ("(1, (-2, 3))", "(1, true, null)", "(-1/3, 1/3)", "(to_int(-4), 2)",
                "(-12, 200 USD, 5 EUR)", "(-1, $-2) * 2", "(3, 2) + (0, -4)", "to_sequence(-8)"):
        for args in ("3, -1, true, true", "6, 3, false, false"):
            yield "justify", ["eval", f"justify({seq}, {args})"]
    for palette in ("red=blue", "red=", "red=bold 17", "red=#112233", "red=green,green=red"):
        yield "palette", ["eval", "--colors", palette, "justify((-10, 3, $-1), 6, -1, true, true)"]
    for operand in ("to_balance(1)", "to_balance(0)", "to_balance(2)"):
        for other in ("1", "0", "to_balance(2)"):
            for op in ("<", ">", "==", ">=", "<=", "!=", "+", "-", "*", "/"):
                if op != "/" or other != "0":
                    yield "balance", ["eval", f"{operand} {op} {other}"]
    for n in (79, 80, 81, 255, 256, 257, 1023, 1024, 1025, 1026, 1027):
        for sep in (" + ", "; ", ", "):
            yield "chain", ["eval", sep.join(str(i % 8 + 1) for i in range(n))]
    for n in (80, 81, 120, 128, 129):
        yield "chain", ["eval", "("*n+"23"+")"*n]
    for n in (1023, 1024, 1025, 1026):
        line = "+".join(["2"]*n)
        for expr in ("("+line+")+4", "4+("+line+")", "7500"+"-3"*n, "*".join(["1"]*n),
                     "+".join(["2.75"]*n), "+".join(["1*2"]*n), ";".join(["2+3"]*n),
                     ", ".join(["2+3"]*n), "2;"+line, line+";3", "3, "+line, line+", 3"):
            yield "chain", ["eval", expr]
    for end in ("1.,2", "1.,25", "1., 2"):
        yield "chain", ["eval", "1+"*81+end]


def main(reference, candidate, out):
    rows = []
    for group, args in expressions():
        argv = ["--now=2030/06/15", *args]
        original = invoke(reference, argv)
        actual = invoke(candidate, argv)
        if original[0] not in (0, 1) or (group == "trace" and original[0] != 1):
            raise ValueError(("unexpected Ledger result", group, argv[-1][:100], original))
        rows.append(dict(group=group, argv=argv, reference=original, candidate=actual, match=original == actual))
    out.write_text(json.dumps(rows, ensure_ascii=False, indent=2)+"\n")
    if len(rows) != 577 or len({tuple(row["argv"]) for row in rows}) != 577:
        raise ValueError("missing or duplicate context check")
    failed = [r["argv"][-1][:100] for r in rows if not r["match"]]
    print("Ledger context", Counter(r["group"] for r in rows), "different", len(failed))
    if failed:
        raise ValueError(failed[:12])


if __name__ == "__main__":
    main(*(Path(path).resolve() for path in sys.argv[1:]))
