"""Check exact frequency output and separately validate nondeterministic ties."""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile


def records(rows):
    return b''.join(b','.join(b'"' + value.replace(b'"', b'""') + b'"' for value in row) + b'\r\n'
                    for row in rows)


def cases():
    source = b'a,b,c\n' + b'x,y,z\n'*4 + b'i,j,k\n'*2
    for selection in ('2', '3,1', '3-1', '2,2,1', '!1', '!', '1-3'):
        for flags in ([], ['-n'], ['-na', '-l2']):
            yield 'projection', ['-s', selection, *flags], source, 'in.csv'
    marker = '\U0010feff'.encode()
    for kind, header, vals in (
        ('raw', b'\x80', [b' \xff ', b'\xff', b'\x00\xff', b'']),
        ('valid-marker', marker, [b' '+marker, marker, b'\xef\xbf\xbd', b'']),
        ('mixed-marker', marker, [b' '+marker+b' ', marker, b'\xff', b'\xef\xbf\xbd']),
        ('unicode', b'foo', ['\u2002水\u3000'.encode(), '水'.encode(), b'\x1c', b'']),
        ('nulls', b'', [b'', b' \t ', b'(NULL)', b'\x1f']),
        ('quoted', b'a,b\t', [b'\t"a,\xff', b'x\ny', b'x\ty', b'\x00']),
        ('binary', b'key', [bytes(range(256)), b'\xf0\x80', b'\xc3', b'\x80']),
    ):
        data = records([[header]]+[[value] for i, value in enumerate(vals) for _ in range(4-i)])
        for flags in ([], ['--no-nulls'], ['-a', '--limit=2'], ['-s1', '-j4', '-l0']):
            yield kind, flags, data, 'in.csv'
        if header == marker:
            yield kind, ['-s', marker.decode()], data, 'in.csv'
    for flags in ([], ['-a'], ['-l0'], ['-al3']):
        yield 'limit', flags, records([[b'h']] + [[str(i).encode()] for i in range(1,14) for _ in range(i)]), 'in.csv'
    yield 'blank', [], b'', 'in.csv'
    yield 'headers', [], b'a,b\n', 'in.csv'
    yield 'tsv', ['-s2'], b'x\ty\n1\ta\n2\ta\n', 'in.tsv'
    yield 'tsv-override', ['-d,', '-s2'], source, 'in.tsv'
    yield 'delimiter', ['-d;', '-s2'], b'x;y\nx;\xff\n', 'in.csv'
    yield 'bom', ['-s', 'a'], b'\xef\xbb\xbf'+source, 'in.csv'
    yield 'duplicate', ['-s', 'x[1],x[0]'], b'x,x\na,b\na,b\n', 'in.csv'


def execute(exe, flags, data, source, output):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        cmd = [exe, 'frequency', *flags]
        if source:
            (root/source).write_bytes(data)
            cmd.append(source)
        if output:
            cmd.extend(['-o',output])
        p = subprocess.run(cmd, cwd=root, capture_output=True, timeout=10, input=b'' if source else data)
        if source and (root/source).read_bytes() != data:
            raise ValueError('input modified')
        files = {p.name:p.read_bytes() for p in root.iterdir() if p.name != source}
        return p.returncode, p.stdout, p.stderr, files


def digest(x):
    return hashlib.sha256(x).hexdigest()


def receipt(result):
    return [result[0],digest(result[1]),digest(result[2]),{k:digest(v) for k,v in result[3].items()}]


def exact(candidate, ref):
    for name, flags, data, filename in cases():
        for source, out in ((None,None), (filename,None), (filename,'out.csv'), (filename,'out.tsv')):
            if not source and name == 'tsv':
                continue
            want = execute(ref,flags,data,source,out)
            if (want[0] or want[2] or sorted(want[3]) != ([out] if out else [])
                    or bool(want[1]) == bool(out) or (out and not want[3][out])):
                raise ValueError(('bad reference', name, flags, source, out, want))
            got = execute(candidate,flags,data,source,out)
            if got != want:
                print('mismatch', name, flags, source, out, got[0], repr((got[2] or got[1])[:70]))
            yield [name, flags, source, out, digest(data), receipt(want), receipt(got), got == want]


def ties(candidate, ref):
    # streaming-stats ranks by count only. HashMap breaks ties arbitrarily,
    # including at the --limit boundary. Validate the rank and the multiset.
    for values in ([b'c',b'x',b'b',b'e',b'd',b'm',b'e',b'd'],
                   [b'\xff',b'\x80',b'q',b'\x80',b'\xff',b'q',b'\x00'],
                   [b'',b'(NULL)',b'b',b'y',b'y',b'z',b'z']):
        data = records([[b'h']]+[[v] for v in values])
        counts = Counter(values)
        for asc in (False,True):
            order = sorted(counts, key=counts.get, reverse=not asc)
            lines = [b'h,'+(v or b'(NULL)')+b','+str(counts[v]).encode()+b'\n' for v in order]
            for limit in (0,1,2,3):
                flags = (['-a'] if asc else []) + ['-l',str(limit)]
                top = lines[:limit] if limit else lines
                want = execute(ref,flags,data,None,None)
                ranked = want[1].split(b'\n')[1:-1]
                if (want[0] or want[2] or want[3] or not want[1].startswith(b'field,value,count\n')
                    or not want[1].endswith(b'\n') or Counter(r+b'\n' for r in ranked)-Counter(lines)
                    or [r.rsplit(b',',1)[1]+b'\n' for r in ranked] != [r.rsplit(b',',1)[1] for r in top]):
                    raise ValueError(('unexpected tie ranks', flags, want, top))
                # Use the deterministic first appearance for the candidate.
                expected = (0,b'field,value,count\n'+b''.join(top),b'',{})
                got = execute(candidate,flags,data,None,None)
                if got != expected:
                    print('tie mismatch',flags,got[0],repr(got[1][:60]))
                yield ['ties',flags,None,None,digest(data),receipt(want),receipt(got),got == expected]


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('candidate',type=Path)
    parser.add_argument('reference',type=Path)
    parser.add_argument('receipt',type=Path,nargs='?')
    args = parser.parse_args()
    rows = []
    for fn in (exact, ties):
        part = list(fn(args.candidate.resolve(),args.reference.resolve()))
        print('xsv frequency',fn.__name__,sum(row[-1] for row in part),'/',len(part))
        rows.extend(part)
    if args.receipt:
        args.receipt.write_text(json.dumps(rows,ensure_ascii=False,indent=2)+'\n')
    raise SystemExit(int(len(rows) != 271 or not all(row[-1] for row in rows)))
