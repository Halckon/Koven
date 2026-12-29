"""Check mixed byte/UTF-8 CSV sorting and search on three I/O paths."""
import sys
import tempfile
from pathlib import Path

from xsv_byte_checks import run


def cases():
    marker = '\U0010feff'
    header = ('\ufeffid,' + marker + ',é\r\n').encode()
    rows = (b'1,\xff,Foo\r\n2,\x80,\xff\r\n3,\xc3\xa9,foo\r\n'
            b'4,\x80,bar\r\n5,\x00,baz\r\n6,"\xc3,\n""",\x80foo\r\n'
            b'7,' + marker.encode() + b',\x80foo\r\n8,\xef\xbf\xbd,\xc3\r\n')
    mixed = header + rows
    # Shuffle a complete byte alphabet. CSV quoting keeps line breaks,
    # delimiters and embedded quotes inside a single field.
    alphabet = b''.join(b'"' + bytes([n * 73 % 256]).replace(b'"', b'""') + b'"\n'
                        for n in range(256))
    yield ['sort', '-n'], alphabet
    yield ['search', '-n', '^.$'], alphabet
    yield ['sort', '-s', marker], mixed
    yield ['sort', '-R', '-s', '2'], mixed
    yield ['sort', '-n', '-s', '2,1'], rows
    yield ['sort', '-N', '-s', 'value'], b'value,id\n10,a\n\xff,b\n2,c\n\x80,d\n2,e\n'
    yield ['search', '-s', 'é', '-i', '^foo'], mixed
    yield ['search', '-s', 'é', 'foo$'], mixed
    yield ['search', '-s', marker, '^.$'], mixed
    yield ['search', '-s', marker, '^' + marker + '$'], mixed
    yield ['search', '-s', '2', '-v', '^.$', '-n'], rows
    yield ['search', '-s', marker, '�'], mixed
    # regex 1.0.0 stops its forward scalar scan at the first malformed byte.
    # A literal prefix and an end anchor have different search strategies.
    yield ['search', r'\bé'], b'key\n\xff\xc3\xa9\n\xc3\xa9\n'
    yield ['search', r'\bX'], b'key\n\xffX\n'
    edges = (b'key\n\xffX\n\xff X\n X\xff\nX\xffX\n.\x80 X\n\xff\nX\n'
             + marker.encode() + b'X\n\xff\xc3\xa9X\n\xffXX\n')
    for pattern in (r'\bX', r'\B', r'X\b', r'\bX$', r'(\bX)', r'X',
                    r'(\bX$)', r'\BX$', r'\bX|Z', r'^\B'):
        yield ['search', pattern], edges
    # A malformed neighbor is non-word in xsv's regex 1.0.0. Only
    # patterns with a literal prefix can resume past a malformed byte.
    yield ['search', r'\.\B'], b'key\n.\xff\n'
    marks = (b'key\n.\xff\n\xff.\xff\n.\xffX\n.X\nX.\n\xffX\nX\xff\n\xff.\n'
             + '。X\nX。\néX\n。'.encode() + b'\x80\n\xff' + 'é'.encode() + b'\xc3\n'
             + marker.encode() + b'\xff\n')
    for pattern in (r'\.\b', r'(\.)\B', r'(\.\B)', r'(?:\.|é)\B', r'[.]\B',
                    r'^\.\B', r'\.\B$', r'.\B', r'\W\B', r'X\B', r'é\b',
                    r'。\B', r'。\b', marker + r'\B'):
        yield ['search', pattern], marks
    yield ['search', r'。\B'], 'key\n。\n。X\n'.encode()
    # An end anchor on one alternative cannot force all starts to move
    # to the last valid suffix of the field.
    yield ['search', r'\bX|X$'], edges
    # The prefix class limit counts members after expansion and case
    # folding. Ranges and escapes are not always too broad to skip a byte.
    for pattern in (r'[A-C]\b', r'[\x41]\b'):
        yield ['search', pattern], b'key\n\xffA\n'
    chars = b'key\n\xffA\n\xffC\n\xffa\n\xffZ\nA\xff\n\xff.\xff\n\xff/\xff\n\xff\xce\x91\n'
    for pattern in (r'[A-J]\b', r'[A-K]\b', r'[\x41-\x43]\b', r'[\x41-\x5a]\b',
                    r'[\u{0041}]\b', r'(?i)[A-C]\b', r'(?i)[A-F]\b', r'[Α-Γ]\b', r'[Α-Ω]\b',
                    r'[.-/]\B', r'[\.]\B', r'([\x2e])\B', r'[\w]\b', r'[^Z]\b'):
        yield ['search', pattern], chars
    # Unicode 10 predates CJK Extension G. Preserve Extension B,
    # punctuation, and the supplementary variation selectors.
    yield ['search', r'\bX'], 'k\n\U00030000X\nX\n'.encode()
    yield ['search', r'\p{L}\B'], 'k\n\U00030000\nX\nAX\n'.encode()
    eras = 'k\n。X\n\U00020000X\n\U00030001X\n\U000e0100X\nX\n'.encode()
    for pattern in (r'\bX', r'\BX'):
        yield ['search', pattern], eras
        yield ['search', pattern], eras + b'\xffX\n'
    # Simple folding adds non-ASCII equivalents to two ASCII classes.
    # Either one can push a class past regex-syntax's ten-member limit.
    folded = b'k\n\xffG\n\xffK\n\xffO\n\xffS\n\xffA\nK\nS\n'
    for pattern in (r'(?i)[G-K]\b', r'(?i)[O-S]\b', r'(?i)[H-K]\b',
                    r'(?i)[P-S]\b', r'(?i)[A-E]\b', r'[G-K]\b'):
        yield ['search', pattern], folded
    yield ['search', '-i', r'[G-K]\b'], folded
    valid = header + b'1,' + marker.encode() + b',ok\n2,z,ok\n'
    yield ['sort', '-s', marker], valid
    yield ['search', '-s', marker, '^.$'], valid


def check(candidate, reference, root):
    passed = total = 0
    for i, (args, data) in enumerate(cases()):
        source = root / f'{i}.csv'
        source.write_bytes(data)
        for mode in ('stdin', 'file', 'output'):
            path = None if mode == 'stdin' else source
            ref = root / f'{i}.ref' if mode == 'output' else None
            dest = root / f'{i}.out' if mode == 'output' else None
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
    print('xsv sort/search', passed, '/', total)
    return int(total != 216 or passed != total)


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as folder:
        sys.exit(check(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), Path(folder)))
