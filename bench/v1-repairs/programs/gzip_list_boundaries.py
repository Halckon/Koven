"""Check how much input pigz needs to diagnose degenerate DEFLATE alphabets."""
import argparse
from pathlib import Path

from gzip_list_checks import run


HEADER = bytes.fromhex("1f8b08000000000000ff")
# Raw DEFLATE reports the original strict parser error. Only -lt uses pigz's
# distinction between invalid codes and a stream that needs more input.
CASES = (
    ("05000000", "incomplete Huffman alphabet", ""),
    ("05"+"00"*34, "incomplete Huffman alphabet", ""),
    ("05"+"00"*35, "incomplete Huffman alphabet", "invalid code -- missing end-of-block"),
    ("04002449", "repeat without preceding length", ""),
    ("04c0810800000000207feb0b", "truncated DEFLATE stream", "invalid literal/length code"),
)


def verify(exe, reference):
    failures = 0
    for vector, strict, reason in CASES:
        raw = bytes.fromhex(vector)
        expected = run(reference, ["-lt"], HEADER+raw, {})
        message = f"invalid deflate data ({reason})" if reason else "incomplete deflate data"
        if expected != (1, b"", f"pigz: skipping: <stdin>: corrupted -- {message}\n".encode()):
            raise ValueError((vector, "unexpected pigz result", expected))
        actual = run(exe, ["-lt"], HEADER+raw, {})
        if actual != expected:
            print(vector, "expected", expected, "actual", actual)
            failures += 1
        raw_result = run(exe, ["-dc", "--deflate"], raw, {})
        if raw_result != (2, b"", strict.encode()+b"\n"):
            raise ValueError((vector, "strict diagnostic", raw_result))
    # The other branch of the one-bit literal tree is a valid end-of-block.
    empty = bytes.fromhex("05c0810800000000207feb03")
    member = HEADER+empty+bytes(8)
    expected = run(reference, ["-lt"], member, {})
    if (expected[0] or expected[2] or run(exe, ["-lt"], member, {}) != expected
            or run(exe, ["-dc", "--deflate"], empty, {}) != (0, b"", b"")):
        raise ValueError("valid singleton end-of-block")
    if failures:
        raise ValueError(f"{failures}/{len(CASES)} corrupt listings differed")
    print(f"{len(CASES)} corrupt listings, strict diagnostics and valid singleton passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pigz", type=Path)
    parser.add_argument("upstream", type=Path)
    args = parser.parse_args()
    verify(args.pigz.resolve(), args.upstream.resolve())
