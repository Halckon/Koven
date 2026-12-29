"""Compare private-use scalars and malformed bytes using the real ripgrep CLI."""
import argparse
import json
from pathlib import Path
import subprocess


def cases():
    lo, hi = chr(0x10FE80), chr(0x10FEFF)
    x, y = lo.encode(), hi.encode()
    pure = x + b'X' + y + b'\n'
    mixed = b'\xff' + y + b'X\x80' + x + b'\n'
    all_marks = ''.join(map(chr, range(ord(lo), ord(hi) + 1))).encode()
    yield ['X'], all_marks + b'X\n'
    yield ['-ob', '[' + lo + '-' + hi + ']+'], all_marks + b'\xff\n'
    for data in (pure, mixed):
        for flags in (['X'], ['-F', hi], ['--column', '-ob', 'X'], ['--column', '-ob', hi],
                      ['-Uob', hi], ['-o', '.'], ['-ob', '[^X]'], ['-ob', r'\x{10FEFF}'],
                      ['-r', '$1' + lo, '(' + hi + ')'], ['-o', '-r', '$1' + hi, '(.)'],
                      ['--json', hi], ['--json', '-r', hi + '$0', 'X']):
            yield flags, data
    yield ['-ox', '.' + 'X' + '.'], pure
    yield ['-ob', hi + '{2}'], b'\xff' + y * 2 + b'\xff\n'
    yield ['-Uob', hi + '\\n' + lo], y + b'\n' + x + b'\n'
    yield ['-Uob', '--column', hi + '\\n' + lo], b'xx' + y + b'\n' + x + b'\n'
    yield ['--column', '-ob', '-E', 'utf-8', 'X'], mixed
    yield ['--column', '-ob', '-E', 'none', 'X'], mixed
    yield ['--json', 'X'], mixed + pure
    yield ['--json', '-E', 'utf-8', 'X'], mixed
    yield ['--json', '-E', 'utf-16le', 'X'], ('\ufeff' + hi + 'X\n').encode('utf-16le')
    yield ['-ob', '--no-unicode', r'\xFF'], mixed
    yield ['-ob', '--no-unicode', hi], mixed
    yield ['-ob', '(?-u)\\xff'], mixed
    yield ['--json', '--no-unicode', r'\xFF'], mixed
    for atom in (hi, r'\x{10FEFF}', r'\u{10feff}', r'\U0010FEFF'):
        for flags in (['-ob'], ['--no-unicode', '-ob']):
            yield [*flags, atom + '+'], b'\xff' + y * 2 + b'\xff\n'
    yield ['--no-unicode', '-o', r'\x{10FEFF}'], b'\xff\n'
    yield ['-o', '-M1', '--max-columns-preview', hi], mixed
    yield ['--json', '-r', '$1' + hi, '(.X)'], mixed
    for flags in (['-F', hi], [hi], ['-o', '.'], ['-ob', '[^X]'], ['--json', hi]):
        yield flags, b'\xff\n'
    yield ['-o', '�'], '�'.encode() + b'\xff\n'
    yield ['--column', '-ob', 'X'], '中文éX\n'.encode()
    damaged = b'\xff' + y + b'\xff\n'
    for regex in (r'\B' + hi, hi + r'\B'):
        yield ['-ob', regex], damaged
        yield ['--no-unicode', '-ob', regex], damaged
        yield ['-E', 'utf-8', '-ob', regex], damaged
    yield ['-ob', r'\B' + hi + r'\B'], y * 2 + b'\n'
    yield ['-ob', r'\B!'], b'\x80!\n'
    yield ['-ob', r'\bX\b'], b'\xffX\x80\n'
    yield ['-ob', r'\bX\b'], y + b'X' + x + b'\n'
    yield ['-ob', r'\uD7FF|\uE000|\U0010FFFF'], '\ud7ff\ue000\U0010ffff\n'.encode()
    yield ['-Fob', '\\' + hi], b'\\' + y + b'\n'
    for gap in (b'', b'\n'):
        yield ['-Uob', '--column', r'a\nb'], b'xxa\nb\n' + gap + b'a\nb\n'


def invalid_patterns():
    hi = chr(0x10FEFF)
    for pattern in ('\\' + hi, r'\U0000d800', r'\x{D800}', r'\u{dfff}', r'\uDC00',
                    r'[a\uD800]', r'\U{DFFF}', r'\x{110000}'):
        for flags in (['-ob'], ['--no-unicode', '-ob']):
            yield [*flags, pattern], b'\xffX\xff\n'
    yield ['-ob', '(?-u)\\' + hi], b'\xffX\xff\n'


def run(exe, flags, data):
    proc = subprocess.run([exe, *flags, '-'], input=data, capture_output=True, timeout=5)
    output = proc.stdout
    if '--json' in flags:
        # Ignore timing only. Keep byte counts, offsets, submatches, replacement
        # and the choice of UTF-8 or base64 for each value.
        output = list(map(json.loads, output.splitlines()))
        for obj in output:
            fields = obj['data']
            if 'stats' in fields:
                fields['stats'].pop('elapsed', None)
                fields.pop('elapsed_total', None)
    return proc.returncode, output, proc.stderr


def check(candidate, reference):
    passed = total = 0
    for flags, data in cases():
        want = run(reference, flags, data)
        if want[0] not in (0, 1) or want[2] or (want[0] == 0 and not want[1]):
            raise ValueError(('unexpected reference', flags, want))
        got = run(candidate, flags, data)
        if got == want:
            passed += 1
        else:
            print(total, flags, data[:15], repr(want)[:290], repr(got)[:290])
        total += 1
    for flags, data in invalid_patterns():
        want = run(reference, flags, data)
        if want[0] != 2 or want[1] or not want[2]:
            raise ValueError(('unexpected reference rejection', flags, want))
        got = run(candidate, flags, data)
        if got == want:
            passed += 1
        else:
            print(total, flags, want, got)
        total += 1
    print('rg private-use and malformed bytes', passed, '/', total)
    return int(total != 88 or passed != total)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('candidate', type=Path)
    parser.add_argument('reference', type=Path)
    opts = parser.parse_args()
    raise SystemExit(check(opts.candidate.resolve(), opts.reference.resolve()))
