"""Targeted comparison against the pinned Supercronic executable."""
import json
from hashlib import sha256
import os
from pathlib import Path
import subprocess
import sys

START = '2024-02-29T12:34:56Z'


def expressions():
    for alias in ('yearly', 'annually', 'monthly', 'weekly', 'daily', 'hourly'):
        yield '@' + alias
        yield '@' + alias + ' ignored'
    yield from ('@Daily', '@daily@hourly', '1@daily', '@monthlyX', '0 @weekly',
                '0\f12\f1\f*\f*', '0\v12 1 * *', '0\t12\r1\n* *', '0 12 * * *\u00a0')
    for value in ('000', '+1', '*/+1', '*/001', '*/01', '*/999999999999999999999',
                  '*/-1', '1/5/2', '1-60/3', '?/5', '5-1', '5-1/2,10',
                  'FRI', '*/', '1-2/X', ',,,', ',0,,15,', '*,BAD', 'BAD,*',
                  'BAD,*/0', '*,*/0', '1-80/0', '*/20', '*/60', '*,5-3', '*,5-3/1', '*,*/X'):
        yield f'{value} * * * *'
    for value in ('L', 'LW', '1W', '15W', '1W,15W,L', '0W', '32W', 'XXW',
                  '1-W', '1-5W', '*,BAD', 'L-2', '?,15W', '*/2', '2-1/2,3'):
        yield f'0 8 {value} * MON'
    for value in ('JANuary-March', 'FEB,APRIL', 'APR-SEP/2', 'DEC-FEB/2,APR',
                  'SEPT', 'Foo-BAR', 'JAN-MAR/0', 'MAY-JAN', '012', '+2', ',,,'):
        yield f'0 0 1 {value} *'
    for value in ('01', '07', '7', 'SAT-SUN', 'SUN-Sat', 'MON-FRI', 'Sat,MON#1',
                  '7L', '7#2', 'MON#2', 'TUESDAY#3', 'fRiL', 'FRİ', 'FRİ-SUN', 'Mon#01', 'MON#+1',
                  'MON#0', 'THU#6', 'L', '8L', '8#3', 'BADL', 'BAD#1', '1-2#2',
                  '*,X', 'Mon-Sun/2,Thu', 'MONDAY/2', 'FRI/XX', '*/7', '?'):
        yield f'0 0 * * {value}'
    for value in ('02025', '2024/60', '*/100', '*/1970', '*/059', '*/60', '*/99', '*/0001', '*/01970', '*/59',
                  '2024-2099/10', '2024-2099/999', '2100', '2026-2024/2,2025'):
        yield f'0 0 1 1 * {value}'
    yield from ('*/2 30 0 * * * 2025', 'BAD 30 0 * * * 2025', '0 BAD * * *',
                '0 0 31 DEC ? 2099', '0 0 ? * MON#5', '0 0 L * FRI#5')
    yield from ('0 0 5-2/1 * *', '0 0 * * MON-SUN/2', '0 0 * * * 2026-2024/1',
                '5-1/2 BAD * * *', '1-0/1 * * * * * 2023', '0 0 1 DEC-MAR/2 * 2024')


# These produce an empty time field and an out-of-range access in the
# pinned Go executable. Expect a bounded no-result response in Koven.
EMPTY = ('1-0/1 * * * * * *', '5-1/2 * * * *', '0 5-1/2 * * *', '0 0 1 DEC-MAR/2 *')


def result(exe, expr):
    proc = subprocess.run(['cronexpr', '-t', START, '-n', '3', expr], executable=exe.resolve(),
                          env={**os.environ, 'TZ': 'UTC'}, capture_output=True, timeout=3)
    return proc.returncode, proc.stdout, proc.stderr


def main(reference, candidate, output):
    rows = []
    for expr in expressions():
        expected = result(reference, expr)
        actual = result(candidate, expr)
        if (expected[0] not in (0, 1) or bool(expected[1]) != (expected[0] == 0)
                or bool(expected[2]) != (expected[0] == 1)):
            raise ValueError((expr, expected))
        rows.append(dict(expr=expr, match=expected == actual, exits=[expected[0], actual[0]],
                         stdout=[sha256(r[1]).hexdigest() for r in (expected, actual)],
                         stderr=[sha256(r[2]).hexdigest() for r in (expected, actual)]))
    if len(rows) != 130 or len({r['expr'] for r in rows}) != 130 or sum(r['exits'][0] == 0 for r in rows) != 62:
        raise ValueError('unexpected field inventory')
    for expr in EMPTY:
        header = f'# "{expr}" + "{START}" =\n'.encode()
        code, out, err = result(reference, expr)
        if (code != 2 or out != header or not err.startswith(b'panic: runtime error: index out of range [0] with length 0\n')
                or result(candidate, expr) != (0, header, b'')):
            raise ValueError(('unexpected empty range behavior', expr))
    output.write_text(json.dumps(dict(cases=rows, empty=EMPTY), indent=2)+'\n')
    print('fields', sum(r['match'] for r in rows), '/', len(rows), 'local guards', len(EMPTY))
    return int(not all(r['match'] for r in rows))


if __name__ == '__main__':
    sys.exit(main(*map(Path, sys.argv[1:])))
