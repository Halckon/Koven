"""Build sidecars independently, then run both readers against each valid index."""
from pathlib import Path
from tempfile import TemporaryDirectory
import subprocess
import sys


def run(exe, work, args):
    result = subprocess.run([exe, *args], cwd=work, input=b'', capture_output=True, timeout=5)
    if result.returncode not in (0, 1):
        raise ValueError((exe, args, result.returncode))
    return result.returncode, result.stdout, result.stderr


def cases():
    yield 'a.tsv', b'x\ty\n1,2\t3\n4\t6\n', 0
    yield 'a.tsv', b'x\ty\n1\t\xff\n5\t6\n', 0
    yield 'a.tsv', b'x\ty\n1\t2\n\xef\xbb\xbf"hi\t4"\n5\t6\n', 0
    yield 'a.csv', b'key,n\r\n"\xff\n\x80",3\r\n4,5\n', 0
    yield 'a.csv', b'head\n"\n"\n\xff\n', 0
    yield 'a.csv', b'', 0
    yield 'a.csv', b'x,y\n1\n', 1
    yield 'a.csv', b'a,b\n1,\xff\nz\nk,v\n', 1
    yield 'a.tsv', b'a\tb\n1\t\xff\n\nz\nk\tv\n', 1


def check(candidate, reference):
    if candidate.samefile(reference):
        raise ValueError('same executable')
    count = passed = 0
    with TemporaryDirectory() as tmp:
        for i, (name, raw, code) in enumerate(cases()):
            results = []
            for n, exe in enumerate((reference, candidate)):
                work = Path(tmp) / str(i) / str(n)
                work.mkdir(parents=True)
                source = work / name
                sidecar = work / (name + '.idx')
                source.write_bytes(raw)
                status = run(exe, work, ['index', name])
                data = sidecar.read_bytes() if sidecar.is_file() else None
                if not n and (status[0] != code or data is None):
                    raise ValueError(('unexpected oracle', name, status))
                rows = [status, data]
                if code == 0:
                    for flags in (['-i0'], ['-s1'], ['-ns2'], ['-s8', '-l0']):
                        for reader in (reference, candidate):
                            rows.append(run(reader, work, ['slice', *flags, name]))
                    if not n and rows[2::2] != rows[3::2]:
                        print(i, 'reader mismatch')
                if source.read_bytes() != raw or (sidecar.read_bytes() if sidecar.is_file() else None) != data:
                    raise ValueError('unexpected file mutation')
                results.append(rows)
            count += 1
            passed += results[0] == results[1] and results[0][2::2] == results[0][3::2]
    print('index and slice', passed, '/', count)
    return int(count != 9 or passed != count)


if __name__ == '__main__':
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
