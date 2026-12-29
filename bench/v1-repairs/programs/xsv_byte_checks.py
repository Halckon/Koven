"""Compare raw CSV records on stdin, file input and fresh output files."""
import argparse
from pathlib import Path
import subprocess
import tempfile


def cases():
    all_bytes = bytes(range(256)).replace(b'"', b'""')
    raw = b'x,y\r\n1,"' + all_bytes + b'"\r\n2,\xc3\r\n'
    for args in (['select', 'y,x,y'], ['select', 'x'], ['select', '-n', '2-1'],
                 ['count'], ['count', '-n'], ['slice', '-i', '0'], ['slice', '-s', '1'],
                 ['fmt', '--crlf'], ['fmt', '--quote-always', '-t', ';'], ['fmt', '--ascii'],
                 ['input'], ['fixlengths', '-l', '3']):
        yield args, raw
    marker = '\U0010feff'
    # Real marker-range scalars, a replacement character and an invalid byte
    # are three distinct headers. A BOM belongs to the input, not the first name.
    names = ('\ufeffé,' + marker + ',�,').encode() + b'\xff\n'
    mixed = names + b'\x80,\xff,' + marker.encode() + b',\xef\xbf\xbd\n'
    yield ['select', f'{marker},é,�,4'], mixed
    yield ['select', '4'], mixed
    yield ['slice', '-n'], mixed
    yield ['input', '--quote', "'", '--escape', '\\'], b"h,v\n1,'\\'\xff,z'\n"
    yield ['input', '--no-quoting', '-d', ';'], b'h;v\n1;"\x80,\x00"\n'
    yield ['fixlengths', '-l', '2'], b'x,y,z\n1,\x80,\xff\n\xf0\x9f\n'
    yield ['fmt', '-d', ';', '--quote', "'"], b'a;b\n\xff,\xe2\x82;\x00\n'
    # Valid UTF-8 must not reinterpret private-use characters as single bytes.
    valid = ('é,' + marker + '\n' + marker + ',�\n').encode()
    yield ['select', f'{marker},é'], valid
    yield ['fmt'], valid
    yield ['select', 'h1[1]-h1[0]'], b'h1,h2,h[]3,h4,h1\na,b,c,d,e\n'
    yield ['select', 'y,x'], b'x,y\n1,2\n'
    yield ['count'], b'x,y\n1,2\n'


def run(exe, args, data, source, output):
    command = [exe, *args]
    if source is not None:
        command.append(source)
    if output is not None:
        command.extend(['-o', output])
    proc = subprocess.run(command, input=data if source is None else b'',
                          capture_output=True, timeout=10)
    saved = output.read_bytes() if output is not None and output.exists() else None
    return proc.returncode, proc.stdout, proc.stderr, saved


def destinations(candidate, reference, root):
    data = b'x,y\n1,\xff\n'
    for payload in (data, b'x,y\n1,2\n'):
        for exe in (reference, candidate):
            with tempfile.TemporaryDirectory(dir=root) as work:
                proc = subprocess.run([exe, 'select', 'y', '-o', '-'], input=payload,
                                      cwd=work, capture_output=True, timeout=10)
                ok = (proc.returncode == 0 and not proc.stderr
                      and proc.stdout == b'y\n' + payload.split(b'1,')[1]
                      and not (Path(work) / '-').exists())
                if exe == reference and not ok:
                    raise ValueError('unexpected reference -o - behavior')
                if exe == candidate:
                    yield ok
    for exe in (reference, candidate):
        proc = subprocess.run([exe, 'select', 'y', '-o', root], input=data,
                              capture_output=True, timeout=10)
        ok = proc.returncode == 1 and not proc.stdout and bool(proc.stderr)
        if exe == reference and not ok:
            raise ValueError('unexpected reference directory output behavior')
        if exe == candidate:
            yield ok
    # A local output failure must propagate through Result instead of aborting.
    # The Rust CLI ignores EBADF, so this is a candidate-only error check.
    source = root / 'readonly.csv'
    source.write_bytes(data)
    for args in (['count'], ['select', 'y']):
        with source.open('rb') as sink:
            proc = subprocess.run([candidate, *args], input=data, stdout=sink,
                                  stderr=subprocess.PIPE, timeout=10)
        yield proc.returncode == 1 and b'stdout.write' in proc.stderr and source.read_bytes() == data


def lengths(candidate, reference, root):
    # Inferring a width requires a second pass. Reject stdin before reading
    # it, and reject zero before opening even a missing input or a fresh output.
    for i, value in enumerate((b'\xff', 'é'.encode())):
        data = b'a,b\n1,' + value + b'\n2\n'
        source = root / f'length-{i}.csv'
        source.write_bytes(data)
        for j, (flags, path, status) in enumerate((
            ([], None, 1), (['-'], None, 1),
            (['--length', '0'], None, 1), (['-l0', '-'], None, 1),
            (['--length=0'], source, 1), (['-l', '0'], root / 'missing.csv', 1),
            ([], source, 0), (['--length=2', '-'], None, 0),
        )):
            args = ['fixlengths', *flags]
            dest = root / f'ref-{i}-{j}.csv' if status and (path or '-' in flags) else None
            want = run(reference, args, data, path, dest)
            if (want[0] != status or want[3] is not None or
                    (status and (want[1] or not want[2])) or
                    (not status and (not want[1] or want[2]))):
                raise ValueError(('bad fixlengths reference', args, want))
            out = root / f'rejected-{i}-{j}.csv' if dest else None
            got = run(candidate, args, data, path, out)
            if got != want:
                print('fixlengths mismatch', args, path, got)
            yield got == want
        if source.read_bytes() != data:
            raise ValueError('fixlengths input changed')


def check(candidate, reference, root):
    passed = total = 0
    for i, (args, data) in enumerate(cases()):
        source = root / f'{i}.csv'
        source.write_bytes(data)
        for mode in ('stdin', 'file', 'output'):
            if mode == 'output' and args[0] == 'count':
                continue
            path = None if mode == 'stdin' else source
            ref_out = root / f'{i}.ref' if mode == 'output' else None
            dest = root / f'{i}.out' if mode == 'output' else None
            want = run(reference, args, data, path, ref_out)
            if want[0] or want[2] or not (want[3] if ref_out else want[1]):
                raise ValueError(('bad reference', args, mode, want))
            got = run(candidate, args, data, path, dest)
            total += 1
            if got == want:
                passed += 1
            else:
                print(i, args, mode, got[0], got[2][:70], repr(got[3] or got[1])[:70])
        if source.read_bytes() != data:
            raise ValueError(('source changed', args))
    print('xsv byte records', passed, '/', total)
    outputs = list(destinations(candidate, reference, root))
    print('xsv destinations', sum(outputs), '/', len(outputs))
    widths = list(lengths(candidate, reference, root))
    print('xsv fixlengths', sum(widths), '/', len(widths))
    return int(total != 69 or passed != total or len(outputs) != 5 or not all(outputs)
               or len(widths) != 16 or not all(widths))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('candidate', type=Path)
    parser.add_argument('reference', type=Path)
    opts = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        raise SystemExit(check(opts.candidate.resolve(), opts.reference.resolve(), Path(folder)))
