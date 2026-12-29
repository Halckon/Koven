"""Compare raw line bytes, match positions and encoding handling, with no host relay."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def cases():
    for data in (b'z\xfeABC\x80\nC\xff\n\xe4\xb8\xadaABC\n', b'\xf0\x9f\x98\x80xABC\n',
                 b'\xef\xbb\xbf\xe2\x82ABC\xff\n', b'\xfeABC\npre\xff\n\xffABC\n'):
        for flags in ([], ['--column', '-b'], ['-ob'], ['-Uob'], ['-U'], ['--null-data'],
                      ['-a'], ['-r', 'Y'], ['--passthru'], ['-C1'], ['--encoding=none'],
                      ['-E', 'utf-8'], ['-E', 'utf8', '--column'], ['--encoding=auto']):
            yield [*flags, 'ABC'], data
    for data in (b'ABC', b'ABC\n', b'ABC\r\n', b'\xfeABC\n', b'\xe4\xb8\xadABC\n', b'ABC\0', b'\xffABC\r\n'):
        for n in (len(data)-1, len(data)):
            for flags in ([], ['--crlf'], ['--column'], ['-U'], ['-o']):
                yield ['-M', str(n), *(flags if b'\0' not in data else [*flags, '--null-data']), 'ABC'], data

    # Keep CLI literals distinct from input bytes, including inside previews.
    marker = chr(0x10feff)
    yield ['-r', marker, 'ABC'], b'ABC\n'
    yield ['-Uob', '-r', marker, 'ABC'], b'ABC\n'
    yield ['--column', '--field-match-separator', marker, 'ABC'], b'ABC\n'
    yield ['--column', '--field-match-separator', marker, 'ABC'], b'\xffABC\xfe\n'
    yield ['-r', marker + '$0', 'ABC'], b'\xffABC\xfe\n'
    yield ['-Uo', '-M3', r'ABC\n'], b'ABC\n'
    yield ['-Uo', '--crlf', r'ABC\n'], b'ABC\n'
    yield ['-Uo', '--crlf', r'ABC\nD'], b'ABC\nD\n'
    yield ['-Uo', '--crlf', '-r', 'Y\nZ', 'ABC'], b'ABC\n'
    yield ['-U', '-r', marker + '$0', 'ABC'], b'\xfeABC\xff\n'
    yield ['-Uo', '-M3', '-r', '$0', r'ABC\n'], b'ABC\n'
    yield ['-Uo', '--crlf', '-r', '$0', r'ABC\n'], b'ABC\n'
    yield ['-Uo', '--crlf', '-r', 'X\nY', r'ABC\n?'], b'ABC'
    yield ['-Uo', '--crlf', '-r', 'X\nY', 'ABC'], b'ABC'
    yield ['-M2', '--max-columns-preview', '-r', marker + 'QRS', 'ABC'], b'ABC\n'
    yield ['-Uo', '-M2', '--max-columns-preview', '-r', marker + 'QRS', 'ABC'], b'ABC\n'
    yield ['-M2', '--max-columns-preview', '-r', marker + marker + 'QRS', 'ABC'], b'ABC\n'


def run(exe, args, data, root):
    proc = subprocess.run([exe, *args, '-'], input=data, cwd=root, capture_output=True, timeout=5)
    return proc.returncode, proc.stdout, proc.stderr


def check(candidate, reference, root):
    rows = []
    for args, data in cases():
        expected = run(reference, args, data, root)
        if expected[0] or expected[2] or not expected[1]:
            raise ValueError(('unexpected ripgrep result', args, data, expected))
        got = run(candidate, args, data, root)
        if got != expected:
            print(args, data, expected, got)
        rows.append(dict(args=args, input=data.hex(), stdout=sha256(expected[1]).hexdigest(), match=got == expected))
    return rows


if __name__ == '__main__':
    with tempfile.TemporaryDirectory() as tmp:
        rows = check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), tmp)
    Path(sys.argv[3]).write_text(json.dumps(rows, indent=2) + '\n')
    print('rg bytes', sum(r['match'] for r in rows), '/', len(rows))
    sys.exit(int(len(rows) != 143 or not all(r['match'] for r in rows)))
