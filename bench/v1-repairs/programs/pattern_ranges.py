"""Class endpoints where the consumers of pattern differ. Compare native CLIs."""
from pathlib import Path
import sys
import tempfile
from unicode_checks import run


def checks(name):
    if name == 'goawk':
        for mode in ([], ['-c']):
            # The low bounds are actual input characters, not escape sequences.
            for pattern, sample in (("[\t-\\v]", "a"), ("[\t-\\v]", "\\t"),
                                    ("[\x01-\\a]", "_"), ("[\x01-\\a]", "\\a"),
                                    (r'[a-\x7a]', "b"), (r'[a-\x7a]', "1"),
                                    (r'[\p{Lu}a-\x7a]', "A"), (r'[\p{Lu}a-\x7a]', "1")):
                yield [*mode, '{print match("'+sample+'",$0),RLENGTH}'], pattern.encode()+b'\n'
    elif name == 'jq':
        for c in 'ABZaz':
            yield ['-c',r'test("[A-\\u005A]")'], ('"'+c+'"\n').encode()
    elif name == 'xsv':
        for flags in ([], ['--invert-match']):
            yield ['search',*flags,r'[A-\u005A]'], b'h\nA\nB\nZ\na\nz\n'
    elif name == 'rg':
        for mode in ([], ['--no-unicode']):
            yield [*mode,r'[A-\u005A]', '-'], b'A\nB\nZ\na\nz\n'
    else:
        raise ValueError(name)


def compare(name, reference, candidate):
    failed = total = 0
    with tempfile.TemporaryDirectory() as work:
        for args, data in checks(name):
            expected = run(reference, args, data, work)
            if expected[0] or not expected[1] or expected[2]:
                raise ValueError((args,data,expected))
            actual = run(candidate, args, data, work)
            total += 1
            if actual != expected:
                failed += 1
                print(args, data, expected, actual)
    print(name, total-failed, '/', total)
    return int(bool(failed))


if __name__ == '__main__':
    sys.exit(compare(sys.argv[1], *(Path(a).resolve() for a in sys.argv[2:])))
