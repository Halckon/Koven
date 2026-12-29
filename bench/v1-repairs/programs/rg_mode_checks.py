"""Compare byte-mode patterns, mixed Unicode expressions and rewritten spans."""
from itertools import product
from pathlib import Path
import sys

from rg_unicode_checks import run


def byte_mode():
    text = 'é🙂A汉éé'.encode() + b'\n'
    for data in (text, b'\x80' + text[:-1] + b'\xff\n'):
        for pat in ('.', r'\xc3', r'\xa9', r'\x{e9}', r'\u00e9', 'é', 'é+', '[é]',
                    '[^X]', r'\xC3\xA9', '🙂', r'\x{1F642}'):
            yield ['--no-unicode', '-ob', pat], data
            yield ['-ob', '(?-u)' + pat], data
        for args in (['-obF', 'é'], ['-o', '--column', '.'], ['-r', '[$0]', '.'],
                     ['--json', '.'], ['--json', 'é'], ['-F', '🙂'], ['-ob', '(é)+'],
                     ['-o', '-r', '$1', '$'], ['-Uob', 'é'], ['-o', '-i', 'é']):
            yield ['--no-unicode', *args], data
        for args in (['-ob', '.'], ['-o', '--column', 'é'], ['--json', 'é'], ['-Uob', '.']):
            yield args, data


def mixed():
    for data in ('é🙂A汉éé\n'.encode(), b'\xff' + 'é!🙂\n'.encode(), b'\xc3\xffA\n', b'ABC\n'):
        for pat in ('é', '🙂', r'\w+', r'\bé', r'é\b', r'\B!', r'\b!', r'\bA', r'\B🙂', '.', r'\p{L}+', '汉'):
            yield ['-ob', '-e', r'(?-u)\xff', '-e', pat], data
    for pat in ('é', '!', r'\w+', '🙂'):
        for raw in (r'(?-u)\xA9', r'(?-u)\xFF'):
            yield ['-wob', '-e', raw, '-e', pat], 'é!🙂!é\n'.encode()
    for data in ('éA', 'xéy', '🙂汉', 'a🙂b'):
        for pat in (r'\b', r'\B', r'\w', r'\W'):
            yield ['-ob', '-e', r'(?-u)\xff', '-e', pat], data.encode()
    for pat in ('é', '🙂', '[a-z]+'):
        yield ['-Uob', '-e', r'(?-u)\xAA', '-e', pat], b'\xAA' + pat.encode() + b'\n'


def controls():
    for data in (b'ABC', b'abc\n', 'Ãé'.encode(), b'\xff\n'):
        for flag in ('-ob', '-o', '-nob', '-obH', '-oU'):
            for pat in (r'\b', r'\B', '$', '^', '$|A'):
                yield [flag, pat], data
    for flags in (['-o'], ['-ob'], ['--column', '-o'], ['--json'], ['-o', '-r', '<$0>']):
        for pat in (r'\xC3', r'\x{e9}', r'\u{e9}', r'\xc3\xa9', 'é', '[é]', r'[\u00E9]', r'[\x{e9}]', '[^X]'):
            yield ['--no-unicode', *flags, pat], 'é🙂汉'.encode() + b'\xff\n'


def line_end():
    for data, flags, repl in product((b'a', b'a\nb', b'a\nb\n', b'a\n\nb'),
                                     (['-o', '--column'], ['-Uob'], ['-Uo', '--column'], ['-onb']),
                                     ([], ['-r', 'X'])):
        yield [*flags, *repl, '$'], data


def replacements():
    for pattern, value in product((r'a\n|b', r'[a\nb]', '$', 'a|b'), ('ZZ', '', 'x\ny', '$0')):
        yield ['-Uonb', '--column', '-r', value, pattern], b'aa\nbbb\n'


def check(candidate, reference):
    failed = False
    for group, size in ((byte_mode, 76), (mixed, 75), (controls, 145), (line_end, 32), (replacements, 16)):
        passed = total = 0
        for flags, data in group():
            want = run(reference, flags, data)
            if flags[-1] in ('[é]', '(?-u)[é]', r'[\u00E9]', r'[\x{e9}]'):
                if want[0] != 2 or want[1] or b'Unicode not allowed here' not in want[2]:
                    raise ValueError(('unexpected reference rejection', flags, want))
            elif want[0] not in (0, 1) or want[2]:
                raise ValueError(('unexpected reference', flags, want))
            got = run(candidate, flags, data)
            if got == want:
                passed += 1
            else:
                print(group.__name__, total, flags, data, want, got)
            total += 1
        print('rg', group.__name__, passed, '/', total)
        failed |= passed != total or total != size
    return int(failed)


if __name__ == '__main__':
    sys.exit(check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()))
