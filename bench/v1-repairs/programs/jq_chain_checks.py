"""Adjacent class ranges must not reuse the preceding high bound as a low bound."""
import json
from pathlib import Path
from random import Random
import sys
import tempfile
from unicode_checks import run


def cases():
    yield r'[a-z-\u]', 'a-zA', ''
    sample = ''.join(map(chr, range(128)))+'éαK'
    for expr in (r'[a-z-\u]', r'[a-z-\\u]', r'[A-U-\u]', r'[A-\U-\u]',
                 r'[A-\x5a-\u]', r'[\x41-Z-\u]', r'[\x{41}-Z-\u]',
                 r'[a-z--\u]', r'[-\u]', r'[--\u]', r'[A-\u-\u]',
                 r'[a-z-\u-z]', r'[a-z-\u-\x7a]', r'[a-z-\u-]',
                 r'[\--\u]', r'[A-\\u]', r'[]-\u]', r'[^]-\u]', r'[A-Z\u-z]'):
        yield expr, sample, ''
    # Generate valid adjacent ranges and literal hyphens, also with escaped ends.
    rng = Random(1497)
    seen = set()
    while len(seen) < 160:
        lo = rng.choice(('!', '0', 'A', r'\x41', r'\x{41}', r'\-', '-'))
        hi = rng.choice(('U', 'Z', 'u', 'z', r'\U', r'\u', r'\x55', r'\x{75}', r'\\'))
        tail = rng.choice((r'-\u', r'-\U', r'-\\u', r'--\u', r'\u-z', r'-\u-\x7a',
                           r'\U-\x{7A}', r'\u005A', r'-\u-', r'-\U-\u'))
        expr = '[' + rng.choice(('', '^')) + lo + '-' + hi + tail + ']'
        if expr in seen:
            continue
        seen.add(expr)
        yield expr, sample, rng.choice(('', 'x'))


def compare(ref, candidate):
    failed = total = 0
    with tempfile.TemporaryDirectory() as work:
        for expr, value, flags in cases():
            args = ['-c', '[scan('+json.dumps(expr)+';'+json.dumps(flags)+')]']
            data = (json.dumps(value)+'\n').encode()
            expected = run(ref, args, data, work)
            if expected[0] or not expected[1] or expected[2]:
                raise ValueError((expr, expected))
            actual = run(candidate, args, data, work)
            total += 1
            if actual != expected:
                failed += 1
                print(repr(expr),flags,expected,actual)
    print('jq adjacent ranges', total-failed, '/', total)
    return int(total!=180 or failed!=0)


if __name__=='__main__':
    sys.exit(compare(*(Path(arg).resolve() for arg in sys.argv[1:])))
