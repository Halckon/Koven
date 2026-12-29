"""Replay Ledger's scalar and multi-destination exchanges and compare exact process output."""
from hashlib import sha256
from pathlib import Path
import json
import os
import shlex
import subprocess
import sys


def digest(data):
    return sha256(data).hexdigest()


def invoke(binary, args, data):
    p = subprocess.run([binary, '--args-only', '--columns=80', '-f', '-', *args],
                       input=data, capture_output=True, timeout=10,
                       env=dict(os.environ, LC_ALL='C', TZ='UTC'))
    return p.returncode, p.stdout, p.stderr


def cases(source):
    # Inline prices introduce the target at the valuation date. A direct
    # inverse and a path through EUR must both switch an unpriced register.
    for path in ("regress/price-commodity-created-on-first-use", "baseline/opt-exchange-inline", "regress/1142"):
        data = (source / f"test/{path}.test").read_bytes()
        for block in data.split(b"\ntest ")[1:]:
            command, expected = block.split(b"\n", 1)
            yield path, shlex.split(command.decode()), data, expected.split(b"end test")[0]
    first = (source / "test/regress/price-commodity-created-on-first-use.test").read_bytes()
    for account in ("Broker", "Cash", "Holdings", "Assets"):
        for flags in (["--now", "2024/01/03"], ["--end", "2024/01/04"], ["--now", "2024/01/02"],
                      ["--end", "2024/01/04", "--now", "2024/01/05"], ["--now", "2024/01/05", "--end", "2024/01/04"],
                      ["--now", "2024/01/03", "--no-revalued"], ["--now", "2024/01/03", "--tail", "1"],
                      ["--now", "2024/01/03", "--revalued-only"], []):
            yield "inline", ["reg", account, "-X", "GBP=1.25 EUR", *flags], first, None
    # A lot annotation is not an earlier market quote for an inline
    # price. A real settlement or an existing quote still prices the lot.
    lot = b"2024/01/02 Buy\n    Assets:Cash  5.00 EUR {2.00 GBP}\n    Equity:Opening\n"
    args = ["reg", "Assets", "-X", "GBP=1.25 EUR", "--now", "2024/01/03"]
    for annotation in (b"{2.00 GBP}", b"{GBP 2.00}", b"{{10.00 GBP}}", b"{=2.00 GBP}",
                       b"@ 2.00 GBP", b"@@ 10.00 GBP", b"{2.00 GBP} @ 2.50 USD"):
        data = lot.replace(b"{2.00 GBP}", annotation)
        for flags in ([], ["--head", "1"], ["--tail", "1"]):
            yield "inline-lot", [*args, *flags], data, None
    for prior in (b"commodity GBP\n    format 1.000 GBP\n", b"P 2024/01/01 EUR 2.00 GBP\n",
                  b"2024/01/01 Open\n    Cash    2.00 GBP\n    Equity\n"):
        yield "inline-lot", args, prior + b"\n" + lot, None
    # A bare target still uses the cost before its first quote.
    for data in (lot.replace(b"2.00 GBP", b"GBP2.00"), b"commodity GBP\n    format 1.000 GBP\n\n" + lot):
        yield "ordinary-lot", ["reg", "Assets", "-X", "GBP", "--now", "2024/01/03"], data, None
    fixture = source / 'test/baseline/opt-exchange.test'
    journal = fixture.read_bytes()
    for block in journal.split(b'\ntest ')[1:]:
        command, expected = block.split(b'\n', 1)
        yield 'baseline', shlex.split(command.decode()), journal, expected.split(b'end test')[0]
    for name in ['83B4A0E5', 'exchange-spec-entries', 'value-unround-merged-precision']:
        data = (source / f'test/regress/{name}.test').read_bytes()
        for line in data.decode().splitlines():
            if line.startswith('test reg ') and '-X' in line and ',' in line:
                yield 'regress/' + name, shlex.split(line)[1:], data, None
    # The first quote removes X. The A-B quote is invisible to the prior X
    # balance, so a deferred adjustment belongs on the next cash posting.
    data = b"""2020/01/01 Open
    Assets:A    10 X
    Equity

P 2020/01/02 X 2 B
P 2020/01/03 X 4 A
P 2020/01/04 A 2 B

2020/01/05 Cash
    Assets:C    1 A
    Equity
"""
    for target in ('A,B', 'A!,B', 'B,A', 'B!,A', 'A'):
        yield 'route', ['reg', 'Assets', '-X', target], data, None
    # Bind synthetic amounts before display filtering. Negated predicates
    # may select no rows, which must still be a successful invocation.
    filtered = b"""P 2024/01/01 AAA $1.00
P 2024/02/01 AAA $2.00

2024/01/01 Buy
    Assets:Stock    1 AAA
    Equity
"""
    options = ["reg", "Stock", "-X", "$,EUR", "--now", "2024/03/01"]
    for expr in ("amount", "!amount", "amount>0", "amount<0"):
        args = [*options, "--display", expr]
        yield "filter", args, filtered, b"" if expr in ("!amount", "amount<0") else None
    for price in (b"0.005", b"0.006", b"1.005", b"1.006"):
        yield "half", options, filtered.replace(b"2.00", price), None
    # Cash offsets the displayed total, without selling the holding.
    balanced = b"""2024/01/01 Buy
    Assets:Other    2 DEF {$3} @ $3
    Assets:Cash

P 2024/01/02 DEF $5
P 2024/01/03 DEF $7
"""
    for target in ("$!,DEF", "$,EUR", "EUR,$", "$!,EUR"):
        for mode in ([], ["-V"]):
            yield "cash", ["reg", "-X", target, *mode, "--now", "2024/02/28"], balanced, None
    for target in ('C,A', 'C!,A'):
        for flags in ([], ['--head','5'], ['--tail','5'], ['--revalued-only'], ['--no-rounding'],
                      ['--now','2009/01/06'], ['--end','2009/01/07'], ['--format', '%A | %t | %T\\n']):
            yield 'window', ['reg','-X',target,*flags], journal, None
    for target in ('A','D,A','B,C','F,A','A!,C'):
        yield 'targets', ['reg','-X',target], journal, None


def check(source, reference, candidate, output):
    rows = []
    for name, args, data, expected in cases(source):
        a, b = [invoke(exe, args, data) for exe in (reference, candidate)]
        if a[0] or (not a[1] and expected != b"") or a[2] or (expected is not None and a[1] != expected):
            raise ValueError(("unexpected exchange reference", name, args, a))
        rows.append(dict(group=name, args=args, source=digest(data),
                         stdout=[digest(a[1]), digest(b[1])], match=a == b))
    if len(rows) != 118 or len({(row["source"], tuple(row["args"])) for row in rows}) != len(rows):
        raise ValueError("incomplete or duplicate exchange inventory")
    output.write_text(json.dumps(rows, indent=2) + "\n")
    print("exchange", sum(row["match"] for row in rows), "/", len(rows))
    return int(not all(row["match"] for row in rows))


if __name__ == "__main__":
    sys.exit(check(*map(Path, sys.argv[1:])))
