"""Check jq 1.7.1 literal comparison without parsing JSON numbers as binary64."""
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys


def cases():
    for source, printed, relation in (
        ('95e-1147483647', '1.0E-1147483645', 1),
        ('-95e-1147483647', '-1.0E-1147483645', -1),
        ('4e-1147483647', '0E-1147483646', 0),
        ('-4e-1147483647', '-0E-1147483646', 0),
        ('5e-1147483647', '1E-1147483646', 1),
        ('-5e-1147483647', '-1E-1147483646', -1),
        ('1e-324', '1E-324', 1), ('-1e-324', '-1E-324', -1),
        ('5e-324', '5E-324', 1), ('1e-323', '1E-323', 1),
        ('0', '0', 0), ('-0', '-0', 0), ('0.00', '0.00', 0),
        ('-1.25', '-1.25', -1), ('0.125', '0.125', 1),
    ):
        expected = f'[{printed},{json.dumps(relation == 0)},{json.dumps(relation > 0)}]'
        yield 'zero', source, '[., . == 0, . > 0]', expected

    # Equal values may have different displayed coefficients. Test both orders.
    compare = '[.[0] < .[1], .[0] == .[1], .[0] > .[1], .[1] < .[0], .[1] == .[0], .[1] > .[0]]'
    for group, a, b, order in (
        ('tiny', '1e-324', '2e-324', -1),
        ('tiny', '-1e-324', '-2e-324', 1),
        ('tiny', '-1e-324', '1e-324', -1),
        ('tiny', '1e-324', '1.01e-324', -1),
        ('tiny', '1e-324', '1.00e-324', 0),
        ('tiny', '3e-324', '5e-324', -1),
        ('tiny', '1e-323', '10e-324', 0),
        ('tiny', '1e-325', '1e-324', -1),
        ('tiny', '4e-1147483647', '5e-1147483647', -1),
        ('tiny', '94e-1147483647', '95e-1147483647', -1),
        ('tiny', '95e-1147483647', '1e-1147483645', 0),
        ('tiny', '0e999999999', '-0e-1147483646', 0),
        ('tiny', '1e-2147483648', '0', 0),
        ('precision', '1', '1.0000000000000001', -1),
        ('precision', '-1', '-1.0000000000000001', 1),
        ('precision', '0.10000000000000001', '0.1', 1),
        ('precision', '0.00000100000000000000001', '1e-6', 1),
        ('precision', '1.2500', '125e-2', 0),
        ('precision', '9007199254740993', '9007199254740992', 1),
        ('precision', '-9007199254740993', '-9007199254740992.0', -1),
        ('precision', '9007199254740992.00', '9007199254740992', 0),
        ('large', '1e309', '2e309', -1),
        ('large', '1e1000000000', '1e999999999', 1),
        ('large', '-1e1000000000', '-1e999999999', -1),
        ('large', '1e1000000000', '2e1000000000', 0),
    ):
        tests = [order < 0, order == 0, order > 0, order > 0, order == 0, order < 0]
        yield group, f'[{a},{b}]', compare, json.dumps(tests, separators=(',', ':'))

    # Arithmetic converts a precise literal to binary64 even if the result is zero.
    for source in ('1e-324', '-1e-324', '95e-1147483647', '1.0000000000000001'):
        value = '1' if source == '1.0000000000000001' else '0'
        program = f'[. == {value}, . == ({value}+0), ({value}+0) == ., (. + 0) == {value}]'
        yield 'mixed', source, program, '[false,true,true,true]'

    data = '[1e-324,-0,-1e-324,0,1e-325,-1e-325]'
    yield 'collection', data, 'sort', '[-1E-324,-1E-325,-0,0,1E-325,1E-324]'
    yield 'collection', data, 'unique', '[-1E-324,-1E-325,-0,1E-325,1E-324]'
    yield 'collection', data, 'group_by(.)', '[[-1E-324],[-1E-325],[-0,0],[1E-325],[1E-324]]'
    yield 'collection', data, '[min,max]', '[-1E-324,1E-324]'
    yield 'collection', '[1.0000000000000001,1.0,1,-1]', 'sort', '[-1,1.0,1,1.0000000000000001]'

    # A binary64 result can tie two distinct literals. Select extrema in
    # input order, independently of the permutation used by sort.
    mixed = '[.[0],.[1],(0+0),.[3]] | '
    yield 'mixed', '[1e-324,2e-324,null,-1e-324]', mixed+'[min,max,min_by(.),max_by(.)]', '[-1E-324,-1E-324,-1E-324,-1E-324]'
    yield 'mixed', '[-1e-324,-2e-324,null,1e-324]', mixed+'[min,max,min_by(.),max_by(.)]', '[-2E-324,1E-324,-2E-324,1E-324]'
    yield 'mixed', '[1e-324,2e-324,null,-1e-324]', mixed+'sort', '[1E-324,2E-324,0,-1E-324]'
    yield 'collection', '[1.0,1.00,1.000]', '[min,max,min_by(.),max_by(.)]', '[1.0,1.000,1.0,1.000]'
    yield 'collection', '[]', '[min,max,min_by(.),max_by(.)]', '[null,null,null,null]'


def run(exe, source, program):
    p = subprocess.run(['jq', '-c', program], executable=exe, input=(source + '\n').encode(),
                       capture_output=True, timeout=5)
    return p.returncode, p.stdout, p.stderr


def check(ref, app, out):
    rows = []
    for group, source, program, expected in cases():
        a = run(ref, source, program)
        if a != (0, (expected + '\n').encode(), b''):
            raise ValueError(('reference mismatch', source, program, expected, a))
        b = run(app, source, program)
        if a != b:
            print(group, source, a, b)
        rows.append(dict(group=group, source=source, program=program, codes=[a[0], b[0]],
                         stdout=[r[1].decode() for r in (a, b)], stderr=[r[2].decode() for r in (a, b)],
                         exact=a == b))
    if len(rows) != 54 or len({(r['source'], r['program']) for r in rows}) != 54:
        raise ValueError('unexpected comparison inventory')
    hashes = {k: sha256(p.read_bytes()).hexdigest() for k, p in
              [('driver', Path(__file__)), ('reference', ref), ('candidate', app)]}
    out.write_text(json.dumps(dict(sha256=hashes, rows=rows), indent=2) + '\n')
    counts = Counter(r['group'] for r in rows)
    passed = Counter(r['group'] for r in rows if r['exact'])
    print('exact', sum(passed.values()), '/', len(rows), {k: f'{passed[k]}/{n}' for k, n in counts.items()})
    return int(not all(r['exact'] for r in rows))


if __name__ == '__main__':
    sys.exit(check(*(Path(p).resolve() for p in sys.argv[1:])))
