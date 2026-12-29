"""Separate numeric equality from the host's choice of a representative."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys

from sort_numeric_checks import run


def samples():
    # Historical sbase rows with eight distinct spellings of numeric zero.
    yield 'sort/152', b'a?\na!\n!a\na\nz\nY\nb\x01\nb\n'
    yield 'sort/154', 'ß tab\nÉ 1\né 0\n😀 3\n中 2\n- 4\nβ .7\nΒ 10\n'.encode()
    for count in (2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 15, 16, 17, 24, 31, 32, 33, 39, 40, 41, 48, 64, 128, 512):
        rows = [f'0 value_{i:04d}\n'.encode() for i in range(count)]
        yield f'sequential/{count}', b''.join(rows)
        yield f'reversed/{count}', b''.join(reversed(rows))


def selected(executable, data, lines):
    code, out, err = run(executable, ['-nu'], data)
    if code or err or out not in lines:
        raise ValueError(('expected one input line', code, out, err))
    return lines.index(out)


def check(original, candidate, probe, output):
    binaries = [original, candidate, probe]
    identities = [sha256(path.read_bytes()).hexdigest() for path in binaries]
    if len(set(identities)) != 3:
        raise ValueError('expected distinct programs')
    result = subprocess.run([probe], input=b'', capture_output=True, check=True, timeout=5)
    pairs = [tuple(map(int, line.split())) for line in result.stdout.splitlines()]
    if result.stderr or [n for n, _ in pairs] != list(range(2, 513)) or any(not 0 <= i < n for n, i in pairs):
        raise ValueError('incomplete qsort probe')
    positions = dict(pairs)
    cases = {}
    for name, data in samples():
        lines = data.splitlines(keepends=True)
        n = len(lines)
        if n != len(set(lines)) or name in cases:
            raise ValueError(('non-unique input', name))
        ref = selected(original, data, lines)
        actual = selected(candidate, data, lines)
        cases[name] = dict(input=sha256(data).hexdigest(), lines=n, qsort=positions[n],
                           reference=ref, candidate=actual, exact=ref == actual)
        if ref != positions[n] or actual not in (0, ref):
            raise ValueError(('unexplained representative', name, cases[name]))
    if len(cases) != 52 or identities != [sha256(path.read_bytes()).hexdigest() for path in binaries]:
        raise ValueError('inputs changed during replay')
    output.write_text(json.dumps(dict(programs=identities, cases=cases), indent=2)+'\n')
    print('same representative', sum(x['exact'] for x in cases.values()), '/', len(cases))


if __name__ == '__main__':
    check(*(Path(s).resolve() for s in sys.argv[1:]))
