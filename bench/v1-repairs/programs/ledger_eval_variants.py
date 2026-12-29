"""Check unpriced Ledger arithmetic, conditional values, sequences and percentages."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys


def amounts():
    for expr in ("x=4; x-1", "x=4; x -1", "x=4; x - 1", "x=4; x+1",
                 "str((1 USD + 2 EUR) + (-2 EUR + -1 USD))", "str(1 USD / 2 + 1 EUR / 2)",
                 "{0 USD}","{1 USD} + {-1 USD}","str($-1.00/300)","str(-1.00 USD/300)"):
        yield "amount", expr
    for expr in ['1 USD / 2', '$1.00 / 200', '$1.00 / 199', '$1.00 / 201',
                 '1 USD / 2 + 1 USD / 2', '1 USD / 2 + 1 EUR', '1 USD / 2 + 1 EUR / 2',
                 '1 USD / 2 + 1 EUR == 1 EUR', '$1.00 / 8 + 2 EUR',
                 '$1.00 / 8 == $0.13', '$1.00 / 8 == $0.125', '1.00 USD + {2.003 USD}',
                 '{1.00 USD}/8', 'str($1.00/8)', 'str(1 USD/2)', 'str($1.00/300)',
                 '1.000 USD / 8 + 2 EUR / 3', '$1.00 / 8 + $0.005', '2.00 USD / 3 + 1.00 EUR / 3']:
        yield 'display', expr
    for left, right in [('1 USD', '1 GBP'), ('1 USD', '1'), ('1 USD', '1.00 USD'),
                        ('2 EUR', '-2 EUR'), ('0 USD', '0 EUR'), ('0 USD', '0'),
                        ('USD 3.00', '2USD'), ('$-1.20', '$2.30'), ('£5', '€2'),
                        ('1.25 USD', '0.750 USD'), ('3.00 USD', '3.00 EUR'),
                        ('1 USD + 2 EUR', '1.00 USD + 2.00 EUR'),
                        ('1 USD + 2 EUR', '2 EUR + 1 USD'),
                        ('1 USD + 2 EUR', '1 USD + 2 CAD'),
                        ('2 EUR', '1 USD + 2 EUR'), ('1 USD + 2 EUR', '1 USD'),
                        ('1 USD + 2 EUR', '3 GBP + 1 USD + 2 EUR')]:
        for op in ['+', '-', '==', '!=']:
            yield 'pair', f'({left}) {op} ({right})'
    for expr in ['0 USD', '$0.00', 'str($0.00)', 'str(1 USD + -1 USD)', 'str(1 USD - 1 USD)',
                 '1 USD + -1 USD == 0 USD', '(1 USD + -1 USD) == 0', '(1 USD - 1 USD) == 0',
                 '(1 USD - 1 USD) == 0 USD', '(0 USD + 0 EUR) == 0 GBP',
                 '(1 USD + 1 EUR + -1 EUR + -1 USD) == 0 CAD',
                 '1.00 USD - 1 USD + 2 USD', '1 USD + 1.00 EUR - 1 EUR + 1 EUR',
                 '1 USD + $-1.20 + 2 CAD', 'USD-2 + USD1', '1 USD-3 USD',
                 '$ -1.10 + $2.20', '1,000.00 USD + 3 USD',
                 '1 USD + 2 EUR + 3 CAD + 4 GBP + 5', '1 USD + 2 EUR - 2 EUR - 1 USD',
                 '1 USD + 2 EUR - (2 EUR + 1 USD)', '1 USD + (2 EUR - 1 USD)',
                 'x = 1 USD + 2 EUR; x - 1 USD', 'x = 1 USD + 2 EUR; x + x',
                 '3 GBP - (1 USD + 2 EUR)', '1 USD + 2 EUR + -2 EUR + 3 GBP',
                 '1 USD + 2 EUR == 3', '1 USD + 2 EUR != 3', '1 USD + 0.000 USD',
                 '0.00 USD + 1 USD', '1 USD + 2 EUR + 1.25', '1 USD + 1.00 EUR + 1.00 USD',
                 '{1 USD} + {2 EUR}', '{1 USD} - {2 EUR}', '1 USD + 2 EUR - 1.00 USD + 1 USD']:
        yield "amount", expr



def cases():
    yield from amounts()
    for expr in ('"abc def" 10.00', '10 "ab cd"', '1 "ABC3"', '1 "abc_def"', 'str(1 "ab cd")',
                 'commodity(10 "ab cd")', '1 "a.b"', '1 "ab-c"', 'roundto((1.5, 2.5), 0)',
                 'roundto((1.5, 1/3), 2)', 'roundto((1.5, null), 0)', 'roundto((2.555, (4.555, "txt")), 2)'):
        yield "render", expr
    for expr in ("quantity(1/3)", "quantity(1/3)*3", "clear_commodity(1/3)", "commodity(1/3)",
                 "percent(1/3, 1)", "percent(1, 1/3)", "percent(1/3, 1 USD)", "'a' * (7/3)",
                 "[2020-02-01] + 4/3", "1 USD/2 or 5", "1 USD/2 ? 1 : 2", "1 USD/2 and 1",
                 "(1, 2) < (2, 1)", "(1, 2) >= (2, 1)", "(1, 2, 3) < (4, 5)",
                 "(1, (1, 2)) < (2, (3, 4))", "round($1.00/3) * 3", "int(2.5 EUR)",
                 "unround(1.5, 2.5)", 'to_amount("10.00")'):
        yield "consumers", expr
    for v in ("1", "1.0", "10.0000", "0.000000001", "3."+"0"*240):
        for d in ("3", "7", "128", "6.00"):
            for form in ("({} / {})", "({} / {}) * "+d+" == "+v, "0 - ({} / {})"):
                yield "scale", form.format(v,d)
    for expr in ("1 / 3 * 3", "1 / 3 + 1 / 3 + 1 / 3", "x=1/3; x*3", "1/3 == 0.333333",
                 "2/3 == 1/3 + 1/3", "1/3/3/3/3", "1/3 + 0.0000001", "1000000000000 + 25",
                 "0.000000005 * 0.1", "1 / 0.0000000001", "1.0000000001", "1.234567891 / 2",
                 "1/3 < 0.333333334", "1/3 > 0.333333333", "1/3 <= 0.333333333",
                 "0 - 1/3 > 0 - 0.333333334", "1 / 2000000", "10 / 3.0 * 0.10",
                 "10 div 3", "5 div 2 * 2", "1.234 div 7", "(7 div 2) * 2",
                 "abs(-1/3)", "round(1.23456)", "round(2/3)", "truncated(-2/3)",
                 "truncate(2/3)", "roundto(10/3, 2) / 7", "roundto(-12.5, -1)",
                 "roundto(1/3, 10)", "roundto(250, -2)", "roundto(-250, -2)"):
        yield "arithmetic", expr
    for n in ("-3.5","-2.5","-0.5","0.5","1.5","2.5","3.5","2.50001","2/3","5/2"):
        for fn in ("int","to_int","floor","ceiling"):
            yield "rounding", fn+"("+n+")"
    for expr in ("0 or 7", "42 && 7", "4 or false", "'x' or 'y'", "'a' and 'b'", "0 or 4 and 7",
                 "2 or 1/0", "false and 1/0", "null or 8", "false or null", "0 | 7",
                 "true and 1/3", "1 if false", "1 if 1 < 2 else 0", "1 if true else 1/0",
                 "1/0 if false else 2", "(5 if false else 6) + 1", "2 if false else 3 + 4",
                 "1, 2, 3", "2 + 3, 4 * 5, 6 - 1", "(1, (2, 3))", "(1, true, 'x', null)",
                 "x = 1; x;", "1; 2;", "(x = 1; x;) + 1", "x = 1; (x, 2,)", "1, 2;"):
        yield "control", expr
    for expr in ("100 / 19%", "10 * 19%", "19% * 10", "19% * $1000", "$1000 * 19%",
                 "$1000 / 2.5%", "2.5% * $1000", "($10 + 10 EUR) * 50%", "50% * ($10 + 10 EUR)",
                 "($10 + 10 EUR) / 50%", "1/3 * $1.00", "2/3 * $3", "$19.99 / 2"):
        yield "percent", expr


def run(app, expr):
    r = subprocess.run([app,"--args-only","--columns=80","eval",expr],input=b"",capture_output=True,
                       env={"PATH":"/usr/bin:/bin", "LC_ALL":"C","TZ":"UTC"},timeout=5)
    return [r.returncode, sha256(r.stdout).hexdigest(), sha256(r.stderr).hexdigest()]


def main(ref, app, output):
    rows = []
    for group, expr in cases():
        a,b = run(ref,expr), run(app,expr)
        if a[0] or a[2] != sha256(b"").hexdigest():
            raise ValueError((group,expr,a))
        rows.append(dict(group=group,expr=expr,reference=a,candidate=b,match=a==b))
    counts = Counter(r["group"] for r in rows)
    if len({r["expr"] for r in rows}) != len(rows) or len(rows)!=336:
        raise ValueError((counts,len(rows)))
    output.write_text(json.dumps(rows,indent=2)+"\n")
    failed = [r["expr"] for r in rows if not r["match"]]
    print("eval",len(rows)-len(failed),"/",len(rows), "different", [s[:48] for s in failed[:10]])
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main(*(Path(p).resolve() for p in sys.argv[1:])))
