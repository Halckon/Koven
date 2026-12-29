"""Reject foreign bbolt flags before processing any byte destination."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import tempfile

from bolt_option_checks import run


def invalid():
    # Check each read command against every option registered by its peers.
    commands = {
        'get': ['extra', 'small'], 'keys': ['data'], 'buckets': [], 'page-item': ['4', '0'],
        'page': ['0'], 'pages': [], 'info': [], 'inspect': [], 'dump': ['0'], 'stats': [], 'check': [],
    }
    flags = {
        '--all=T': {'page'}, '--key-only=True': {'page-item'}, '--value-only=F': {'page-item'},
        '--format=bytes': {'get', 'keys', 'page-item'}, '-f bytes': {'keys'}, '--format-value=bytes': {'page'},
        '--parse-format=ascii-encoded': {'get'}, '--from-page=0': {'check'},
    }
    for cmd, fields in commands.items():
        for opt, owners in flags.items():
            if cmd in owners:
                continue
            mode = ['--format=bytes'] if cmd in ('get', 'keys', 'page-item') and opt != '-f bytes' else []
            args = [cmd, *mode, 'seed.db', *fields, *opt.split()]
            if cmd == 'get' and opt == '-f bytes':
                args = ['get', '-f', 'bytes', '--', 'seed.db', *fields]
            yield args, opt.split()[0].split('=')[0]
    # Without '--', even a matching key must not turn an unknown shorthand into a lookup.
    yield ['get', '--format=bytes', 'short.db', 'extra', '-fhex'], '-fhex'


def verify(root, size, programs):
    db = root / 'seed.db'
    subprocess.run([programs.create, db, str(size)], check=True, timeout=10)
    short = root / 'short.db'
    short.write_bytes(db.read_bytes().replace(b'small', b'-fhex'))
    if run(programs.reference, root, ['get', 'short.db', 'extra', '--', '-fhex']) != (0, b'\n', b''):
        raise ValueError('missing short key')
    hashes = {p.name: sha256(p.read_bytes()).hexdigest() for p in (db, short)}
    # With exactly "-f=", Cobra treats '=' itself as the format string.
    # Compare the cause separately from the tool-specific usage footer.
    bad = ['keys', '-f=', 'seed.db', 'data']
    reason = b'formatBytes: unsupported format: =\n'
    code, out, err = run(programs.reference, root, bad)
    if code != 1 or out or not err.startswith(b'Error: ' + reason):
        raise ValueError(('unexpected format reference', code, out, err))
    if run(programs.candidate, root, bad) != (1, b'', reason):
        raise ValueError('lost empty attached format argument')
    rows = []

    def check(args, flag, dest=None):
        result = run(programs.candidate, root, args)
        intact = True
        if dest is not None:
            path = root / dest
            if dest.startswith('existing'):
                intact = path.is_file() and not path.is_symlink() and path.read_bytes() == b'keep'
            else:
                intact = not path.exists() and not path.is_symlink()
        ok = result == (1, b'', ('unknown flag ' + flag + '\n').encode()) and intact
        row = dict(args=args, match=ok, intact=intact)
        if not ok:
            row.update(exit=result[0], stderr=repr(result[2][:120]), stdout=len(result[1]))
        rows.append(row)

    for i, (args, flag) in enumerate(invalid()):
        # --bytes-to is a Koven extension. The upstream oracle receives only
        # the original query, so it must reject the foreign flag itself.
        code, out, err = run(programs.reference, root, args)
        if code != 1 or out or not err.startswith((b'Error: unknown flag:', b'Error: unknown shorthand flag:')):
            raise ValueError(('reference', args, code, err[:120]))
        check(args, flag)
        if args[0] in ('get', 'keys', 'page-item', 'buckets'):
            pos = args.index('--') if '--' in args else len(args)
            for state in ('fresh', 'existing'):
                dest = f'{state}-{i}'
                if state == 'existing':
                    (root / dest).write_bytes(b'keep')
                check([*args[:pos], '--bytes-to', dest, *args[pos:]], flag, dest)
    # The extension itself is forbidden outside the four byte exporters.
    for cmd in ('page', 'pages', 'info', 'inspect', 'dump', 'stats', 'check'):
        fields = ['0'] if cmd in ('page', 'dump') else []
        for state in ('fresh', 'existing'):
            dest = f'{state}-{cmd}'
            if state == 'existing':
                (root / dest).write_bytes(b'keep')
            check([cmd, 'seed.db', *fields, '--bytes-to=' + dest], '--bytes-to', dest)
    if len(rows) != 145 or len({tuple(row['args']) for row in rows}) != 145:
        raise ValueError(('unexpected rejection inventory', len(rows)))
    if {p.name: sha256(p.read_bytes()).hexdigest() for p in (db, short)} != hashes:
        raise ValueError('database changed')
    return dict(size=size, inputs=hashes, format_error=reason.decode(), passed=sum(row['match'] for row in rows), total=len(rows), rows=rows)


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
