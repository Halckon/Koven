"""Compare xsv stats on valid CSV, including sorted mode ties and signed zero."""
import sys
import tempfile
from pathlib import Path

from xsv_byte_checks import run


def cases():
    # streaming-stats clears a tied winner before considering later runs.
    rows = b'3,,c\n2,A,b\n1,B,a\n1,A,a\n3,B,c\n2,,b\n1,A,a\n2,,b\n'
    table = b'n,k,k\n' + rows
    yield ['stats', '--mode'], table
    yield ['stats', '--everything', '--nulls', '-s', 'k[1]-n,n'], table
    yield ['stats', '--mode', '--cardinality', '-n', '-s', '3,1,2'], rows
    yield ['stats', '--mode'], b'v\na\nb\na\nb\nc\nc\nd\nd\n'
    yield ['stats', '--mode'], b'v\n""\n""\na\na\n"z,z"\n"z,z"\n'
    yield ['stats', '--mode'], 'v\n中\n文\na\n中\na\n文\n'.encode()
    yield ['stats', '--median'], b'n\n-1\n1\nNaN\n-1\n'
    yield ['stats', '--median'], b'n\nNaN\n0\n-0\n'
    # The median parses the original lexeme as f64, even in integer columns.
    yield ['stats', '--median'], b'n,z,m\n-0,0,-1\n-00,-0,-0\n-0,0,1\n'
    yield ['stats', '--everything', '--nulls'], b'n,a,b\n-0,0.5,-0\n,-0,0.5\n-0,,\n'
    yield ['stats', '--everything'], b'"hello,there","has\ttab"\n"a,a","b\tb"\n"a,a","b\tb"\n'
    yield ['stats', '--everything'], b'a,b\n'
    yield ['stats', '--everything', '--nulls'], b'a,b,c,d\n,5,1,1.5\n,,,hi\n,15,2.5,2.8\n,10,3,\n'
    # The pinned debug reference panics on i64 overflow. Exercise wraparound
    # separately, only against an explicit release build.
    if '--release' in sys.argv[3:]:
        yield ['stats', '--everything', '-d', ';'], b'v;w\n1;9223372036854775807\n2;1\n3;-1\n'
    yield ['stats', '--cardinality', '--mode'], b'v,w\n1,a\n1,b\n2,b\n2,c\n2,c\n2,c\n'


def paths():
    for args, data in cases():
        for mode in ('stdin', 'file', 'output', 'tsv'):
            yield mode, args, data
    yield 'tsv-input', ['stats', '--everything'], b'a\tb\n1\t2\n3\t4\n'
    yield 'tsv-input', ['stats', '-d', ','], b'a,b\n1,2\n3,4\n'
    yield 'tsv-input', ['stats', '-s', 'b,a'], b'a\tb\n"c,d"\t"x\ty"\n"c,d"\t"x\ty"\n'
    # In each indexed chunk only the numeric prefix contributes to median.
    # With no index, even -j 2 parses a mixed column sequentially.
    for jobs in ('1', '2', '3', '4', '8'):
        args = ['stats', '--median', '-s', 'v', '-j', jobs]
        raw = b'v,k\n1,1\ntext,2\n5,3\n3,4\n'
        yield 'indexed', args, raw
        yield 'file', args, raw
        yield 'indexed', ['stats', '-n', '--median', '-j', jobs], b'x,Q\n1,A\n2,A\ny,B\n5,C\n'
        yield 'indexed', ['stats', '--everything', '-j', jobs], b'v,k\n1,A\ntext,B\n5,B\n3,B\n'
    # Exercise both indexed paths with exactly representable partial statistics.
    for jobs in ('1', '2'):
        yield 'indexed', ['stats', '--everything', '-s', 'k,n,k', '-j', jobs], (
            b'n,k\n1,a\n1,a\n1,a\n1,b\n1,b\n1,b\n1,c\n1,c\n')


def check(candidate, reference, root):
    if candidate.samefile(reference):
        raise ValueError('same executable')
    passed = total = 0
    for i, (mode, args, data) in enumerate(paths()):
        ext = 'tsv' if mode == 'tsv-input' else 'csv'
        source = root / f'{i}.{ext}'
        source.write_bytes(data)
        if mode == 'indexed':
            if run(reference, ['index'], data, source, None) != (0, b'', b'', None):
                raise ValueError('reference index failed')
            if not source.with_suffix('.csv.idx').is_file():
                raise ValueError('missing index')
        path = None if mode == 'stdin' else source
        output = 'csv' if mode == 'output' else 'tsv' if mode in ('tsv', 'indexed') else None
        ref = root / f'{i}.ref.{output}' if output else None
        dest = root / f'{i}.out.{output}' if output else None
        want = run(reference, args, data, path, ref)
        if want[0] or want[2] or not (want[3] if ref else want[1]):
            raise ValueError(('bad reference', args, mode, want))
        got = run(candidate, args, data, path, dest)
        total += 1
        if got == want:
            passed += 1
        else:
            print(i, args, mode, 'expected', want, 'got', got)
        if source.read_bytes() != data:
            raise ValueError(('source changed', args))
    print('xsv stats', passed, '/', total)
    return int(total != (85 if '--release' in sys.argv[3:] else 81) or passed != total)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as folder:
        sys.exit(check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), Path(folder)))
