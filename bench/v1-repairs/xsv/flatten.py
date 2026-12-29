"""Compare xsv flatten on real bytes, including elastic tab stops and truncation."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import tempfile


def cases():
    marker = '\U0010feff'.encode()
    fixtures = {
        'plain': b'a,bcd\n1,2\n3,4\n',
        'empty-cells': b',label\n,\nabc,\n',
        'unicode': 'e\u0301,大海,🦊\n🎵山河,e\u0301x,水\nxxx,🦊,🐝\n'.encode(),
        'tabs': b'a,bbbb,c,d\nx\ty\tz,long\t1\t2,stop,r\t\t\n',
        'header-break': b'"a\nb",muchlonger\nx,y\ns,t\n',
        'header-tabs': b'left\ta,mid\tlonger,end\n1,2,3\n4,5,6\n',
        'field-break': b'abcd,e,fghijkl\n1,"2\n3",4\n5,6,7\n',
        'cells': b'a,bcd\n"1\t2\n3\t4",3\n4,"\t\t"\n',
        'private': marker+b',x\n'+marker+b'ab,\xef\xbf\xbd\nA,B\n',
        'binary': b'h1,h2\n\xffab,\x80x\na\xc3,b\x00\n',
        'mixed': b'h,verylong\n\xe4\xb8\xad\xff,\xe4\xb8\xad\xc3\xa9\n'+marker+b'ab,\xfe\n',
        'binary-header': b'\xc3\xa9\xc3\xa9\xff,t\n\xff,abc\n',
        'binary-tabs': b'\xc3\xa9\xff\t\t,\x80\n\x80\t,\xc3\xa9\t\xff\t\n',
        'private-header': marker+b',h\n'+marker+b'xx,\xffab\n',
        'all-bytes': b'x,y\n"'+bytes(range(256)).replace(b'"', b'""')+b'",\xff\n',
    }
    for name, data in fixtures.items():
        for flags in ([], ['-n'], ['-c0'], ['--condense=1'], ['-c', '3']):
            yield name, flags, data, 'data.csv'
    for sep in ('', '===', 'a\tb', '\n\t\n', '\U0010feff', '新\n行'):
        for name in ('cells', 'mixed'):
            yield name, ['--separator', sep], fixtures[name], 'data.csv'
    yield 'empty', [], b'', 'empty.csv'
    yield 'header-only', [], b'first,second\n', 'header.csv'
    yield 'explicit', ['-d', ';', '-s', ''], b'a;b\nx\ty;\xff\nz;q\n', 'data.csv'
    yield 'tsv', [], b'a\tb\n1\t2\n', 'data.tsv'
    yield 'tsv-override', ['-d,'], b'a,b\n1,2\n', 'data.tsv'


def run(exe, flags, data, source):
    with tempfile.TemporaryDirectory() as root:
        if source:
            (Path(root)/source).write_bytes(data)
        cmd = [exe, 'flatten', *flags] + ([source] if source else [])
        result = subprocess.run(cmd, input=b'' if source else data,
                                capture_output=True, timeout=10, cwd=root)
        if sorted(p.name for p in Path(root).iterdir()) != ([source] if source else []):
            raise ValueError("unexpected files")
        if source and (Path(root)/source).read_bytes() != data:
            raise ValueError("input changed")
        return result.returncode, result.stdout, result.stderr


def identity(result):
    return [result[0], sha256(result[1]).hexdigest(), sha256(result[2]).hexdigest()]


def unequal():
    data = b'k,v\na,1\nb\n'
    for sep in ('#', '', 'a\tb', '\n\t', '雪\t月\nfin', 'a\tb\n\tc', '\n'):
        yield ['-s', sep], data
    yield [], data
    yield [], b'k,v\nb\n'
    yield ['-n'], b'k,v\nb\n'
    yield ['-n', '-s', ''], b'a,b\nk,v,w'
    yield ['-d', ';'], b'k;v\ra;1\rb'
    yield [], b'\xef\xbb\xbfk,v\r\na,\xff\r\n\r\nb,c,d'
    yield [], b'k,v\n\n\n\na,b\n\nx\ny,z\n'
    yield [], b'x,y\n' + '海,\U0010feff'.encode() + b'\nx'
    for flags in (['-s', ''], ['-s', '\t'], ['-c2'], ['-c0', '-s', '']):
        yield flags, b'k,long\n"a\n2",b\nx\n'
        yield flags, b'"k\nlong",v\na,"a\nb\tc"\nc,d,e'
        yield flags, b'k,v\n"a\n\xff",b\nq,"1\n2"\nb,c,d'


def check(candidate, reference, receipt):
    rows = []
    for name, flags, data, filename in cases():
        for source in (None, filename):
            want = run(reference, flags, data, source)
            if want[0] or want[2] or (not want[1] and name not in ('empty', 'header-only')):
                raise ValueError((name, flags, source, want))
            got = run(candidate, flags, data, source)
            if got != want:
                print(name, flags, source, 'got', got[0], repr((got[2] or got[1])[:80]),
                      'want', repr(want[1][:80]))
            rows.append([name, flags, source, sha256(data).hexdigest(), identity(want), identity(got)])
    for i, (flags, data) in enumerate(unequal()):
        for source in (None, 'data.csv'):
            want, got = (run(exe, flags, data, source) for exe in (reference, candidate))
            if want[0] != 1 or not want[2].startswith(b'CSV error: record '):
                raise ValueError((i, source, want))
            if i in (0, 1, 7) and (want[1] != (b'' if i == 1 else b'k   a\nv   1\n#\n')
                                   or b'record 2 (line: 3, byte: 8)' not in want[2]):
                raise ValueError((i, 'unexpected partial output', want))
            rows.append([f"unequal-{i}", flags, source, sha256(data).hexdigest(), identity(want), identity(got)])
    if receipt:
        receipt.write_text(json.dumps(rows, ensure_ascii=False, indent=2)+'\n')
    passed = sum(r[-2] == r[-1] for r in rows)
    print('xsv flatten', passed, '/', len(rows))
    return int(passed != len(rows) or len(rows) != 238)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('candidate', type=Path)
    parser.add_argument('reference', type=Path)
    parser.add_argument('receipt', type=Path, nargs='?')
    args = parser.parse_args()
    raise SystemExit(check(args.candidate.resolve(), args.reference.resolve(), args.receipt))
