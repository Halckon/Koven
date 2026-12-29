"""Compare xsv slice, including partial writes and preservation on invalid flags."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def cases():
    valid = b'a,b\n1,2\n3,4\n'
    malformed = [b'a,b\n1,2\n3\n4,5\n6,7,8\n', b'\xef\xbb\xbfx,y\r\n"q\nq",\xff\r\n1\r\n3,4\r\n',
                 b'h\n\n\xe9\x9b\xaa\n1,2\n\xff\n', b'a,b\r\n\r\n1,2,3\r\n4,5\n']
    for raw in malformed:
        for flags in ([], ['-n'], ['-s2'], ['-i0'], ['-s1', '-l1'], ['--len=0'], ['-ns2', '-e3'],
                      ['-s3'], ['-e1'], ['-s8'], ['-s1', '-e1']):
            for dest in (None, 'out.csv'):
                yield 'width', raw, '-', flags, dest
    for flags in (['-i0', '-s0'], ['-e1', '-l2'], ['-s2', '-e1'], ['-ns3', '-e0'],
                  ['-i2', '-l1'], ['-i0', '-e0', '-l0'], ['-s0', '--start=0'],
                  ['-s', 'x'], ['--index=-1'], ['-l', '18446744073709551616'],
                  ['--end=2147483648'], ['--start=4294967296', '--end=4294967295'],
                  ['--start=+1'], ['--end='], ['-n', '-n'], ['--no-headers=1'],
                  ['--indxe'], ['-d', '雪'], ['--help'], ['-nh'], ['-Q'], ['z.csv']):
        for dest in (None, 'out.csv'):
            yield 'args', valid, 'source.csv', flags, dest
    for name, raw in [('source.tsv', b'a\tb\n1\t"x,y"\n2\t"y\tz"\n'), ('source.csv', b'a,b\n1,"a\tb"\n'),
                      ('source.csv', b''), ('source.csv', b'\xef\xbb\xbfh1,h2\nx,\xff\n'),
                      ('source.tsv', b'h;i\n1;2\n')]:
        for flags in ([], ['-n'], ['-i1'], ['-d;', '-s0']):
            for dest in (None, 'out.tsv'):
                yield 'delimiter', raw, name, flags, dest
    for raw in (valid, b'', b'h\n', b'h\r\n\xff\r\n'):
        for flags in ([], ['-n'], ['-i0'], ['-i2'], ['-s9'], ['-s9', '-l0'], ['-ns3','-l1'],
                      ['--start=18446744073709551615'], ['-n', '--start=18446744073709551615']):
            for dest in (None, 'out.csv'):
                yield 'indexed', raw, 'source.csv', flags, dest
    # The same BOM is field data during a sequential scan and a signature
    # after a non-sequential indexed seek. A short index fails before output.
    for flags in ([], ['-s0'], ['-s1'], ['-ns2'], ['-s1', '-l0']):
        for dest in (None, 'out.tsv'):
            yield 'indexed', b'a,b\n1,2\n\xef\xbb\xbf3,4\n', 'source.csv', flags, dest
            yield 'sequential', b'a,b\n1,2\n\xef\xbb\xbf3,4\n', 'source.csv', flags, dest
    # After a real seek the line counter starts at one. The absolute record
    # number and byte offset stay unchanged, even when a different input
    # delimiter makes the indexed record invalid or the index is partial.
    for dest in (None, 'out.csv'):
        yield 'indexed', b'a,b\n1,2\n3,4;5\n', 'source.csv', ['-d;', '-s1'], dest
        yield 'indexed', b'a,b\n1,2;3\n4,5\n', 'source.csv', ['-d;', '-s0'], dest
        yield 'partial-index', b'a,b\n1,2\n3,4\n5\n', 'source.csv', ['-s1'], dest
    for group in ('short-index', 'zero-index', 'missing-offset'):
        for dest in (None, 'out.csv'):
            yield group, valid, 'source.csv', [], dest
    for flags in (['-s'], ['--index'], ['--len'], ['--start=0', '--len=0']):
        yield 'args', valid, '-', flags, None


def digest(data):
    return sha256(data).hexdigest()


def run(exe, work, args, raw):
    proc = subprocess.run([exe, *args], cwd=work, input=raw, capture_output=True, timeout=8)
    if proc.returncode not in (0, 1):
        raise ValueError((args, proc.returncode, proc.stderr))
    files = sorted((p.name, digest(p.read_bytes())) for p in work.iterdir())
    return proc.returncode, proc.stdout.hex(), proc.stderr.hex(), files


def check(candidate, reference, report):
    ids = [digest(p.read_bytes()) for p in (candidate, reference)]
    if ids[0] == ids[1]:
        raise ValueError('same executable')
    records = []
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        for i, (group, raw, name, flags, dest) in enumerate(cases()):
            args = ['slice', *flags]
            if dest:
                args.extend(['-o', dest])
            if name != '-':
                args.append(name)
            pair = []
            for exe in (reference, candidate):
                work = root / str(i) / str(len(pair))
                work.mkdir(parents=True)
                if name != '-':
                    (work / name).write_bytes(raw)
                if dest:
                    (work / dest).write_bytes(b'prior\x00\xff')
                if group == 'partial-index':
                    result = subprocess.run([reference, 'index', name], cwd=work, capture_output=True, timeout=8)
                    if result.returncode != 1 or b'CSV error: record 3' not in result.stderr:
                        raise ValueError('unexpected upstream failure')
                if group == 'indexed':
                    subprocess.run([reference, 'index', name], cwd=work, capture_output=True, check=True, timeout=8)
                if group in ('short-index', 'zero-index', 'missing-offset'):
                    side = {'short-index': b'x' * 7, 'zero-index': bytes(8),
                            'missing-offset': (2).to_bytes(8, 'big')}[group]
                    (work / (name + '.idx')).write_bytes(side)
                pair.append(run(exe, work, args, raw if name == '-' else b''))
            records.append(dict(group=group, args=args, data=digest(raw), reference=pair[0],
                                candidate=pair[1], match=pair[0] == pair[1]))
    if len(records) != 280 or ids != [digest(p.read_bytes()) for p in (candidate, reference)]:
        raise ValueError(('incomplete replay or changed executable', len(records)))
    with report.open('x') as f:
        json.dump(dict(candidate=ids[0], reference=ids[1], driver=digest(Path(__file__).read_bytes()),
                       cases=records), f, indent=2)
    for group in sorted({r['group'] for r in records}):
        items = [r for r in records if r['group'] == group]
        print(group, sum(r['match'] for r in items), '/', len(items))
    return int(not all(r['match'] for r in records))


if __name__ == '__main__':
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
