"""Compare jq 1.7.1 --slurpfile decimal formatting and missing separators."""
import json
from hashlib import sha256
from pathlib import Path
import subprocess
import sys
import tempfile


def inputs():
    for n in ('+.1e2147483648', '+1.e2147483648', '+1.20e1', '-1.0000E+000002',
              '0.0000000', '.00000000000100', '-.00000001234', '-.00', '-0.', '00000',
              '+.1234567890123456789012345678901234567890e+20', '0000001.234500e-000000000000000000000003'):
        yield 'decimal', n
    mantissas = ('+.1', '+1.', '+1.20', '00000.0150', '-0.00', '0', '-1', '5', '-5', '45', '95', '-999', '1.25', '0.000000000000005')
    for e in ('-999999999999999999999999', '-2147483648', '-1147483649', '-1147483648',
              '-1147483647', '-1147483646', '-1147483645', '-1000000000', '-999999999',
              '-325', '-324', '-323', '-100', '-7', '-6', '-5', '0', '+1', '2', '+3',
              '308', '309', '999999998', '999999999', '1000000000', '1000000001',
              '2147483647', '2147483648', '+999999999999999999999999'):
        yield 'exponent', '{"k":[' + ','.join(m + 'e' + e for m in mantissas) + ']}'
    for token in ('+.e2147483648', '+1.e--234', '1.2e+', '.1e-', '+.1e123abc'):
        yield 'invalid', token
    for prefix, suffix in (('{"a" ', '}'), ('[1 ', ']'), ('{"a":1 ', '}'), ('"🌲"\n{"雪" ', '}')):
        for token in ('1', '2', 'true', 'null', '"a"', '[]', '{}', '1true', '"\\x"', '1e+'):
            for end in (suffix, '', ' ', '\n'):
                yield 'separator', prefix + token + end
    for token in ('[1 :', '{"a":1 :', '{"a",1}', '{"a"]', '{"a"', '{"a"}'):
        yield 'separator', token


def run(exe, cwd):
    r = subprocess.run(['jq', '-nc', '--slurpfile', 'x', 'input', '$x'], executable=exe,
                       cwd=cwd, input=b'', capture_output=True, timeout=5)
    return r.returncode, r.stdout, r.stderr


def reject(token):
    raise ValueError(token)


def check(ref, app, out):
    rows = []
    with tempfile.TemporaryDirectory() as t:
        for group, source in inputs():
            (Path(t) / 'input').write_bytes(source.encode())
            a, b = run(ref, t), run(app, t)
            if a[0] != (0 if group in ('decimal', 'exponent') else 2):
                raise ValueError((source, a))
            valid = True
            if b[0] == 0:
                try:
                    json.loads(b[1], parse_constant=reject)
                except ValueError:
                    valid = False
            if a != b or not valid:
                print(source, a, b)
            rows.append(dict(group=group, source=source, codes=[a[0], b[0]],
                             stdout=[sha256(r[1]).hexdigest() for r in (a, b)],
                             stderr=[sha256(r[2]).hexdigest() for r in (a, b)],
                             valid=valid, exact=a == b and valid))
    if len(rows) != 212 or len({r['source'] for r in rows}) != 212:
        raise ValueError("unexpected decimal inventory")
    out.write_text(json.dumps(rows, indent=2) + '\n')
    print('exact', sum(r['exact'] for r in rows), '/', len(rows),
          'invalid JSON', sum(not r['valid'] for r in rows))
    return int(not all(r['exact'] for r in rows))


if __name__ == '__main__':
    sys.exit(check(*(Path(p).resolve() for p in sys.argv[1:])))
