"""Replay bbolt read flags against closed Go-created databases in a private directory."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import tempfile


def cases(db, names):
    nested = ['data', 'inner', 'k"v']
    for fmt in ('auto', 'ascii-encoded', 'hex', 'bytes', 'redacted'):
        yield ['keys', '-f' + fmt, db, *nested]
        yield ['keys', db, *nested, '-f=' + fmt]
    yield ['keys', db, 'data', '--format=auto', '-fhex']
    yield ['keys', '-fhex', db, 'extra', '--format', 'bytes']
    yield ['keys', db, *nested, '-f', 'bytes']
    yield ['get', db, *nested, '00ff', '--parse-format=hex', '--format=bytes']
    yield ['check', names]
    yield ['keys', '--', names, '--db', '--sub']
    yield ['keys', names, '-fbytes', '--', '--db', '--sub', '-fx']
    yield ['get', names, 'extra', '--', '--=ok']
    yield ['get', '--format=bytes', names, '--', '--db', '--sub', 'marker']
    yield ['get', names, '--parse-format=hex', '--', '--db', '--sub', '-fx', '00ff']
    yield ['get', names, '--', '--db', '--sub', '-fx', '键']
    yield ['stats', names, '--', '--']
    yield ['pages', '--', db]
    yield ['page', db, '--all=True']
    yield ['page', db, '--all', '--all=FALSE', '0']
    for flag in ('true', 'True', 'TRUE', '1', 't', 'T', 'false', 'False', 'FALSE', '0', 'f', 'F'):
        yield ['page-item', db, '4', '0', '--format=bytes', '--key-only=' + flag]
    yield ['page-item', db, '4', '0', '--value-only=T', '--key-only=False']


def run(app, root, args):
    result = subprocess.run([app, *args], cwd=root, capture_output=True, timeout=10)
    return result.returncode, result.stdout, result.stderr


def verify(folder, size, programs):
    db = folder / f'seed{size}.db'
    names = folder / f'names{size}.db'
    subprocess.run([programs.create, db, str(size)], check=True, timeout=10)
    # Same-width names preserve page offsets and relative order. Check the
    # resulting B+tree with the original bbolt before any query on it.
    data = db.read_bytes()
    for old, new in ((b'data', b'--db'), (b'inner', b'--sub'), (b'k"v', b'-fx'), (b'small', b'--=ok')):
        if old not in data or len(old) != len(new):
            raise ValueError(('unexpected fixture', old))
        data = data.replace(old, new)
    names.write_bytes(data)
    inputs = {p.name: sha256(p.read_bytes()).hexdigest() for p in (db, names)}
    rows = []
    for args in cases(db.name, names.name):
        expected = run(programs.reference, folder, args)
        if expected[0] or not expected[1] or expected[2]:
            raise ValueError(('reference', args, expected[0], expected[2]))
        actual = run(programs.candidate, folder, args)
        row = dict(args=args, match=actual == expected, stdout=sha256(expected[1]).hexdigest())
        if actual != expected:
            row.update(exit=actual[0], error=repr(actual[2][:160]), output=sha256(actual[1]).hexdigest())
        rows.append(row)
    if len(rows) != 38 or len({tuple(row['args']) for row in rows}) != 38:
        raise ValueError('unexpected positive inventory')
    if {p.name: sha256(p.read_bytes()).hexdigest() for p in folder.iterdir()} != inputs:
        raise ValueError('snapshots or directory changed')
    return dict(size=size, inputs=inputs, passed=sum(row['match'] for row in rows), total=len(rows), rows=rows)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ('candidate', 'reference', 'create'):
        parser.add_argument(name, type=lambda p: Path(p).resolve(strict=True))
    programs = parser.parse_args()
    results = []
    for size in (4096, 16384):
        with tempfile.TemporaryDirectory() as folder:
            results.append(verify(Path(folder), size, programs))
    print(json.dumps(dict(programs={k: sha256(p.read_bytes()).hexdigest() for k, p in vars(programs).items()},
                          results=results), indent=2, ensure_ascii=False))
    raise SystemExit(int(any(r['passed'] != r['total'] for r in results)))
