"""Replay UTF-8 word counts from GNU coreutils 9.12 without requiring GNU wc."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile


def cases():
    # The control characters and NEXT LINE stay inside a word. WORD JOINER
    # and the three no-break spaces separate words in GNU's default mode.
    for point in (0x1C, 0x1D, 0x1E, 0x1F, 0x84, 0x85, 0x86, 0x200B, 0xFEFF):
        yield '-w', 'x' + chr(point) + 'x', b'1\n'
    for point in (9, 10, 11, 12, 13, 32, 0xA0, 0x1680, 0x2007, 0x2028,
                  0x2029, 0x202F, 0x205F, 0x2060, 0x3000):
        yield '-w', 'x' + chr(point) + 'x', b'2\n'
    yield '-w', '\x85', b'1\n'
    yield '-w', 'a\x85\x85a', b'1\n'
    yield '-w', 'x \x85 y', b'3\n'
    yield '-wmcl', '中\x85字\u3000中', b'      0       2       5      14\n'
    yield '-wmcl', 'a\x85\nB', b'      1       2       4       5\n'
    yield '-m', '中ßΣ', b'3\n'


def check(exe, gnu=False):
    env = dict(os.environ, LC_ALL='en_US.UTF-8' if gnu else 'C')
    env.pop('POSIXLY_CORRECT', None)
    command = [exe] if gnu else [exe, '--utf8']
    if gnu:
        version = subprocess.check_output([exe, '--version'], env=env, timeout=5)
        if not version.startswith(b'wc (GNU coreutils) 9.12\n'):
            raise ValueError('GNU coreutils wc 9.12 required for reference checks')
    utf8_boundaries(command, env)
    failures = 0
    for count, (option, text, expected) in enumerate(cases(), 1):
        p = subprocess.run([*command, option], input=text.encode(), env=env,
                           capture_output=True, timeout=5)
        if (p.returncode, p.stdout, p.stderr) != (0, expected, b''):
            print(option, ascii(text), expected, (p.returncode, p.stdout, p.stderr))
            failures += 1
    print(exe, count - failures, '/', count)
    return failures


def compare_previous(exe, previous):
    # The malformed-scalar sentinel must never reach Char(). These compare
    # Koven versions and are intentionally separate from the GNU reference.
    samples = [([option], text.encode()) for option, text, _ in cases()]
    for raw in (b"\xff", b"\x85", b"\xc2", b"a\x80b", b"\xed\xa0\x80",
                b"\xf4\x90\x80\x80", b"\xff \x00a", "😀".encode(), chr(0x10FFFF).encode()):
        samples.append((["--utf8", "-wmclL"], raw))
    # Byte mode sees the trailing A0 in the encodings of U+00A0 and U+2060.
    changed = {(("-w",), b"x\xc2\xa0x"), (("-w",), b"x\xe2\x81\xa0x")}
    pending = changed.copy()
    for argv, data in samples:
        old, new = [subprocess.run([binary, *argv], input=data, capture_output=True, timeout=5)
                    for binary in (previous, exe)]
        key = (tuple(argv), data)
        expected = old.stdout
        if key in changed:
            pending.remove(key)
            if old.stdout != b"1\n":
                raise ValueError(("unexpected #997 result", argv, data, old))
            expected = b"2\n"
        if old.returncode or old.stderr or (new.returncode, new.stdout, new.stderr) != (0, expected, b""):
            raise ValueError((argv, data, old, new))
    if pending or len(samples) != 39:
        raise ValueError(("incomplete #997 corpus", pending, len(samples)))
    print("unchanged", len(samples)-len(changed), "A0 transitions", len(changed), "/", len(samples))


def scan_boundaries(exe):
    # Check the byte-only loop against fixed expectations and the width-aware path.
    rows = [(b"", 0, 0, 0), (b"a\t\n\r\v\f b", 1, 2, 8), (b"x\x00y\xffz", 0, 1, 3),
            (b"\xa0", 0, 0, 0), (b"x\xa0x", 0, 2, 2),
            (b"x\x9f\xa1x", 0, 1, 2), (b"\xa0x\xa0\xa0y\xa0", 0, 2, 2),
            (b"x\x1cy\x85z\r\n", 1, 1, 3), (b" a "*8192, 0, 8192, 24576)]
    env = dict(os.environ, LC_ALL="C")
    env.pop("POSIXLY_CORRECT", None)
    for data, lines, words, width in rows:
        for flags, expected in (("-l", [lines]), ("-w", [words]), ("-lwc", [lines, words, len(data)]),
                                ("-lwmL", [lines, words, len(data), width])):
            result = subprocess.run([exe, flags], input=data, env=env, capture_output=True, timeout=5)
            fields = list(map(int, result.stdout.split()))
            if result.returncode or result.stderr or fields != expected:
                raise ValueError((flags, len(data), result))
    print("byte scan", len(rows)*4)
    # The two word counts change in opposite directions, leaving the total unchanged.
    with tempfile.TemporaryDirectory() as folder:
        Path(folder, "left").write_bytes(b"x\xa0x")
        Path(folder, "right").write_bytes(b"\xa0")
        p = subprocess.run([exe, "-wmclL", "left", "right"], cwd=folder, env=env,
                           capture_output=True, timeout=5)
        expected = b"0 2 3 3 2 left\n0 0 1 1 0 right\n0 2 4 4 2 total\n"
        if (p.returncode, p.stdout, p.stderr) != (0, expected, b""):
            raise ValueError(("multi-file A0", p))
    print("multi-file A0 1")


def utf8_boundaries(command, env):
    # A stray continuation byte is invalid, while U+0120 ends in A0 but is a letter.
    rows = [(b"x\xa0x", b"      0       1       2       3       2\n"),
            (b"x\xc2\xa0x", b"      0       2       3       4       3\n"),
            (b"x\xc4\xa0x", b"      0       1       3       4       3\n")]
    for data, expected in rows:
        p = subprocess.run([*command, "-wmclL"], input=data, env=env, capture_output=True, timeout=5)
        if (p.returncode, p.stdout, p.stderr) != (0, expected, b""):
            raise ValueError(("UTF-8 A0", data, p))
    print("UTF-8 A0", len(rows))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('executable', type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--previous', type=Path, help='also compare byte mode and invalid UTF-8 with #997')
    mode.add_argument('--gnu', action='store_true', help='verify samples with the reference executable')
    args = parser.parse_args()
    exe = args.executable.resolve()
    scan_boundaries(exe)
    if args.previous:
        compare_previous(exe, args.previous.resolve())
    raise SystemExit(int(bool(check(exe, args.gnu))))
