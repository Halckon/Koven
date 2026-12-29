"""Replay Ledger's multi-destination register and compare exact process output."""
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
    if len(rows) != 50 or len({(row["source"], tuple(row["args"])) for row in rows}) != len(rows):
        raise ValueError("incomplete or duplicate exchange inventory")
    output.write_text(json.dumps(rows, indent=2) + "\n")
    print("exchange", sum(row["match"] for row in rows), "/", len(rows))
    return int(not all(row["match"] for row in rows))


if __name__ == "__main__":
    sys.exit(check(*map(Path, sys.argv[1:])))
