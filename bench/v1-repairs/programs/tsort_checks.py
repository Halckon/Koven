"""Byte-for-byte sbase tsort probes including the partial order on cycles."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile


def cases():
    # Captured using sbase 52f075d1 under LC_ALL=C, with argv[0] set to tsort.
    yield b'\xff a b \x80', 0, b'b\n\x80\n\xff\na\n', b''
    yield b'\xff \xff \x80 \x80 a a \xc3\xa9 \xc3\xa9', 0, b'a\n\x80\n\xc3\xa9\n\xff\n', b''
    yield b'x\x00drop \xff\ny\n', 0, b'x\ny\n', b''
    yield b'\xff a a b a b', 0, b'\xff\na\nb\n', b''
    yield b'\xc0\xaf a a \x80', 0, b'\xc0\xaf\na\n\x80\n', b''
    yield b'\xed\xa0\x80 \xf4\x90\x80\x80', 0, b'\xed\xa0\x80\n\xf4\x90\x80\x80\n', b''
    yield b'\xf0\x9f', 2, b'', b'tsort: odd number of tokens in input\n'
    yield b'\x81 \x80\n\x80 \x81\n', 1, b'\x80\n\x81\n', b'tsort: loop detected between \x81 and \x80\n'
    yield b'\xff\t\xfe\r\n\xfe\v\xff\n', 1, b'\xfe\n\xff\n', b'tsort: loop detected between \xff and \xfe\n'
    yield ('中 '.encode()+b'\xff \xff '+'中'.encode(), 1, '中\n'.encode()+b'\xff\n',
           b'tsort: loop detected between \xff and '+'中\n'.encode())
    yield (b'\x80 a a \x80\n\xfe \xff \xff \xfe\n', 1, b'a\n\x80\n\xfe\n\xff\n',
           b'tsort: loop detected between \x80 and a\ntsort: loop detected between \xff and \xfe\n')
    yield b'', 0, b'', b''


def check(exe, folder, file_output=False):
    failures = 0
    for index, (data, status, out, err) in enumerate(cases(), 1):
        output = folder / str(index)
        flags = ['--bytes-to', output] if file_output else []
        p = subprocess.run(['tsort', *flags], executable=exe, input=data, capture_output=True,
                           env=dict(os.environ, LC_ALL='C'), timeout=5)
        raw = output.read_bytes() if output.is_file() else None
        expected_file = out if file_output and status != 2 else None
        if (p.returncode, p.stdout, p.stderr, raw) != (status, b'' if file_output else out, err, expected_file):
            print(index, data, p.returncode, p.stdout, p.stderr, raw)
            failures += 1
    if index != 12:
        raise ValueError("incomplete tsort byte probes")
    print(exe.name, 'file' if file_output else 'direct', index-failures, '/', index)
    return failures


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('executable', type=Path)
    parser.add_argument('--sbase', action='store_true', help='verify fixtures against the original tsort')
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as d:
        failures = check(args.executable.resolve(), Path(d))
        if not args.sbase:
            failures += check(args.executable.resolve(), Path(d), True)
            bad = subprocess.run([args.executable.resolve(), '--bytes-to', ''], input=b'\xff a',
                                 capture_output=True, timeout=5)
            if bad.returncode != 2 or bad.stdout or not bad.stderr:
                raise ValueError('empty output path must not write to stdout')
    raise SystemExit(int(bool(failures)))
