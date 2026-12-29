"""Strict native minigrep path checks plus separate IGNORE_CASE observations.

Usage: python3 -B minigrep_paths.py ORIGINAL BOOK REPORT_JSON
A differing path result fails the check. The four known environment gaps
are reported independently and never counted as direct CLI matches.
"""
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
from tempfile import TemporaryDirectory


DIRECTORY = b'Application error: Is a directory (os error 21)\n'
NON_DIRECTORY = b'Application error: Not a directory (os error 20)\n'
MISSING = b'Application error: No such file or directory (os error 2)\n'


def paths(work):
    for name in ('.', 'empty', 'dir', 'dir/', 'dir/.', 'dir/..', 'link-dir'):
        yield name, name, DIRECTORY
    for name in ('input/child', 'input/', 'input//child', './input/./child',
                 'input/../child', 'input/sub/child', 'dir/雪/child', 'link-dir/雪/child'):
        yield name, name, NON_DIRECTORY
    yield 'fifo/child', 'fifo/child', NON_DIRECTORY
    yield 'absolute', str(work / 'dir/雪/child'), NON_DIRECTORY
    for name in ('missing', 'missing/child', 'missing/input/child', 'dir/input/child',
                 'dir/../missing', 'empty/child', 'dangling/child'):
        yield name, name, MISSING


def run(exe, work, args, value=None):
    env = {} if value is None else {b'IGNORE_CASE': value}
    p = subprocess.run([exe, *args], input=b'', cwd=work, env=env, capture_output=True, timeout=5)
    return p.returncode, p.stdout.decode(), p.stderr.decode()


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def check(original, book, output):
    binaries = (digest(original), digest(book))
    if binaries[0] == binaries[1]:
        raise ValueError("expected distinct Rust Book and Koven binaries")
    rows = {}
    limits = {}
    env = {}
    with TemporaryDirectory(dir=output.parent) as tmp:
        work = Path(tmp)
        (work / 'empty').mkdir()
        (work / 'dir').mkdir()
        (work / 'dir/雪').write_bytes(b'file')
        (work / 'link-dir').symlink_to('dir')
        os.mkfifo(work / 'fifo')
        (work / 'link-file').symlink_to('input')
        (work / 'é').write_bytes(b'file')
        (work / 'dangling').symlink_to('missing')
        (work / 'input').write_bytes(b'file')
        for name, path, expected in paths(work):
            a, b = (run(exe, work, ['a', path]) for exe in (original, book))
            if a != (1, '', expected.decode()):
                raise ValueError(('upstream path', name, a))
            rows[name] = dict(original=a, book=b, exact=a == b)
        # Path aliases depend on the host's resolution rules. Native
        # diagnostics are preserved independently of strict path cases.
        for name in ('link-file/child', 'INPUT/child', 'e\u0301/child'):
            a, b = (run(exe, work, ['a', name]) for exe in (original, book))
            if a not in ((1, '', NON_DIRECTORY.decode()), (1, '', MISSING.decode())):
                raise ValueError(('alias', name, a))
            if b != a and not (a[2] == NON_DIRECTORY.decode() and b == (1, '', MISSING.decode())):
                raise ValueError(('unexpected alias result', name, a, b))
            limits[name] = dict(original=a, book=b, exact=a == b)
        (work / 'input').write_bytes(b'Rust:\nsafe, fast, productive.\nPick three.\nTrust me.')
        for name, value in [('unset', None), ('empty', b''), ('zero', b'0'), ('one', b'1'),
                            ('unicode', '否'.encode()), ('invalid-utf8', b'\xff')]:
            a, b = (run(exe, work, ['rUsT', 'input'], value) for exe in (original, book))
            enabled = name not in ('unset', 'invalid-utf8')
            if a != (0, 'Rust:\nTrust me.\n' if enabled else '', '') or b not in (a, (0, '', '')):
                raise ValueError(('environment', name, a, b))
            env[name] = dict(IGNORE_CASE_hex=None if value is None else value.hex(),
                             original=a, book=b, exact=a == b)
    if len(rows) != 24 or len(env) != 6 or len(limits) != 3:
        raise ValueError('incomplete minigrep coverage')
    if binaries != (digest(original), digest(book)):
        raise ValueError('executable changed during replay')
    for section, group in [('paths', rows), ('aliases', limits), ('IGNORE_CASE', env)]:
        print(section, sum(x['exact'] for x in group.values()), '/', len(group),
              'differ:', [k for k, v in group.items() if not v['exact']])
    report = dict(system=platform.system(), machine=platform.machine(), driver=digest(Path(__file__)),
                  original=binaries[0], book=binaries[1], paths=rows, aliases=limits, environment=env)
    with output.open('x') as f:
        json.dump(report, f, ensure_ascii=False, indent=2)
        f.write('\n')
    return int(not all(row['exact'] for row in rows.values()))


if __name__ == '__main__':
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
