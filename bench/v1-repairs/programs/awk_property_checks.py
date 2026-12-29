"""Match GoAWK's Unicode classes and exact parse failures, in byte and rune mode."""
from pathlib import Path
import sys
import tempfile

from unicode_checks import run


def probes():
    for mode in ([], ["-c"]):
        # Match all occurrences. A positive match alone cannot test the complement.
        for atom in (r"\pL", r"\PN", r"\p{^Lu}", r"\P{^Ll}", r"\p{Greek}", r"\P{Han}",
                     r"\p{^Any}", r"\P{^ASCII}", r"\p{Assigned}", r"\p{lowercase-letter}",
                     r"\P{decimal_number}", r"\p{ m }", r"\p{S}", r"\p{Z}", r"\p{Old_Italic}",
                     r"\p{LC}", r"\p{C}", r"\p{P}", r"\p{^Unassigned}", r"\p{^Zs}",
                     r"\P{^L}", r"\p{N}", r"\p{Nd}", r"\p{Latin}", r"\p{Cyrillic}"):
            for pattern in (atom + "+", "[^" + atom + "-x]"):
                yield [*mode, r'{ x="x-aAZ !2٣Ⅳ௰ĀλἈ;中𠀀ǅ𐌀́🧭\u0378"; print match(x,$0),RLENGTH,gsub($0,"<&>",x),x }'], pattern.encode()+b"\n", 0
        for pattern in (r"[\p{^Lu}-\x20]", r"[\P{Lu}-\x20]", r"[\P{^L}\PN]", r"\pL\PN",
                        r"[\d-\pL]", r"[\D-\P{^Lu}]", r"[\s-\pL]", r"[\w-\p{Nd}]",
                        r"[\P{^Lu}--\x7A]", r"[^\p{Nd}a-\x7A]", r"[\p{^L}A-\x{5a}]", r"[\p{Nd}\x41-\x5a]",
                        r"(?i)\w\p{L}*", r"\P{S}\s", r"[\D\P{L}]", r"[\p{_s}\W]",
                        r"(?i)\p{Lu}", r"(?i)\P{Ll}", r"(?i)\P{ASCII}", r"\Q\p{Invalid}\E"):
            yield [*mode, r'{ x="Xλa- ſK٣\v\u00a0\\p{Invalid}"; print gsub($0,"<&>",x),x }'], pattern.encode()+b"\n", 0
        # Assertions use ASCII word boundaries even under case folding. Check
        # literal and dynamic regexes, including expressions without a class.
        yield [*mode, r'BEGIN {print match("αAα",/\b\w+\b/),match("αAα",/\p{Greek}\b/)}'], b"", 0
        for pattern in (r"\bA\b", r"\Bα", r"\p{Greek}\B", r"\B\p{Greek}\b", r"\b_\b",
                        r"(?i)α\b", r"(?i)\B\w\B", r"(?i)\b\p{Lu}\b", r"\b\w+\b"):
            yield [*mode, r'{ x="αAα αα 中_Ⅳ K ３a"; print match(x,$0),RLENGTH,gsub($0,"<&>",x),x }'], pattern.encode()+b"\n", 0
        for pattern in (rb"\p{NotAScript}", rb"\P{^NoSuchCategory}", rb"[\p{^Nope}]", rb"\p{^}",
                        rb"\p{}", rb"\pX", rb"\P", rb"\P{Greek", rb"\p{^Lu", rb"[\P{XX}-x]",
                        rb"\p{^^Lu}", rb"\P{---}", rb"\p{1234}", rb"\p{Nope}" + b"\xff",
                        rb"[\P{XX}]" + b"\x80", b"\\P{Foo\xfftail}", b"\\p{X\x80", rb"\p{Nope}**"):
            yield [*mode, '{ print "before"; print match("",$0) }'], pattern+b"\n", 1
        for pattern in (r"\p{Invalid}", r"[\P{^Bogus}]", r"\p{Lu", r"\pX"):
            yield [*mode, 'BEGIN { print "before"; print match("a",/'+pattern+'/) }'], b"", 1


def check(candidate, reference):
    total = failures = 0
    with tempfile.TemporaryDirectory() as tmp:
        for args, data, code in probes():
            expected = run(reference, args, data, tmp)
            if expected[0] != code or not expected[2 if code else 1]:
                raise ValueError((args, data, expected))
            actual = run(candidate, args, data, tmp)
            total += 1
            if actual != expected:
                failures += 1
                print(args, data, expected, actual)
    if total != 204:
        raise ValueError("incomplete Unicode property checks")
    print(total-failures, "/", total)
    return int(bool(failures))


if __name__ == "__main__":
    sys.exit(check(*(Path(arg).resolve() for arg in sys.argv[1:])))
