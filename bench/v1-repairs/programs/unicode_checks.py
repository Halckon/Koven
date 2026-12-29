"""Compare generated Unicode and raw octets, including AWK character operations."""
import argparse
from pathlib import Path
import subprocess
import tempfile


# A POSIX name closes only its own brackets. In a range starting with
# an escape, the second '-' can be the upper endpoint.
CLASS_PATTERNS = (
    # Unicode properties are whole members, never range endpoints.
    rb'[\pL-\x20]', rb'[\p{Lu}-\x20]', rb'[\p{^L}-\x20]', rb'[\p{Greek}-\x25]',
    b'[[:alnum:]{1001}]', b'[[:alpha:](?=]',
    rb'[\n--\x20]', rb'[\x00--\x20]', rb'[\012--\x20]',
)


def cases():
    for mode in ([], ["-c"]):
        for pattern in CLASS_PATTERNS:
            yield [*mode, '{ print match("x",$0) }'], pattern+b'\n'
        # A bad byte is valid input, a replacement, or a single literal
        # separator. Only an actual regex pattern must be valid UTF-8.
        yield [*mode, r'BEGIN { x="A\xffB"; print split(x,a,"\xff"),a[1],a[2]; print match(x,"�"),RLENGTH }'], b''
        yield [*mode, r'BEGIN { print split("",a,"bad\xff"); x="ab"; print gsub("a","\x80",x),x }'], b''
        yield [*mode, r'BEGIN { x="\xff"; print match(x,"\xef\xbf\xbd"),match(x,"\u10FEFF"),x }'], b''
        yield [*mode, r'BEGIN { x="\u10FEFF"; print match(x,x),RLENGTH,split(x "\xff",a,x),a[2] }'], b''
        yield [*mode, r'BEGIN { FS="\xff" } { print NF,$1,$2 }'], b'a\xffb\n'
        yield [*mode, r'BEGIN { RS="\xff" } { print NR,$0 }'], b'a\xffb\n'
        # -F forwards the separator verbatim. Only -v decodes byte escapes.
        yield [*mode, '-F', r'a\xff', '{ print FS,NF,$1,$2 }'], b'a\xffb\n'
        yield [*mode, '-F', r'\xff', '{ print FS,NF,$1,$2 }'], 'aÿb\n'.encode()
        yield [*mode, '-v', r'FS=\xff', '-F', ':', '{ print NF,$1,$2 }'], b'a\xffb\n'
        # Quoted literal spans and escaped operators are not syntax.
        yield [*mode, r'BEGIN { print match("x*.[z]", "\\Q*.[z]\\E"),RLENGTH }'], b''
        yield [*mode, r'BEGIN { print match("\\q", "\\Q\\q\\E"),match("*","\\*") }'], b''
        yield [*mode, r'BEGIN { print match("aaa", "a+?"), match("1","\\d+"),match("?", "[?*]") }'], b''
        # A one-byte literal separator is allowed to split inside UTF-8.
        for sep in (r'\xa9', r'\xc3'):
            yield [*mode, r'BEGIN { x="\xc3\xa9"; print split(x,a,"'+sep+r'"),a[1],a[2] }'], b''
            yield [*mode, r'BEGIN { FS="'+sep+r'" } { print NF,$1,$2 }'], b'\xc3\xa9\n'
            yield [*mode, r'BEGIN { RS=""; FS="'+sep+r'" } { print NF,$1,$2,$3,$4 }'], "aéB\nCéD\n\n".encode()
        # Values assigned by -v are unescaped after reading the command line.
        yield [*mode, '-v', r'x=\xc3\xa9', r'BEGIN { print x=="é",match(x,/é/),RLENGTH }'], b''
        yield [*mode, r'BEGIN { x="\xf0" "\x9f" "\x98" "\x80"; print x=="😀",match(x,/😀/),RLENGTH }'], b''
        yield [*mode, r'BEGIN { x="abc中\xc3" "\xa9" "中😀"; print x=="abc中é中😀",match(x,/é/),RSTART,RLENGTH }'], b''
        # A literal replacement character is not an invalid octet. A
        # regular expression sees both as the replacement character.
        for data in (b"A\xffB\n", "A�B\n".encode()):
            yield [*mode, 'BEGIN { FS="�" } { print NF }'], data
            yield [*mode, '{ print split($0,f,"�"), split($0,g,/�/) }'], data
        # Byte escapes and concatenation can form complete UTF-8 sequences.
        # Match by rune, but keep the exact bytes for & and byte-mode offsets.
        yield [*mode, r'BEGIN { x="\xc3\xa9"; print gsub(/�/,"!",x),x }'], b""
        for value in (r'\xc2\x80\xdf\xbf', r'\xe0\xa0\x80\xed\x9f\xbf\xee\x80\x80\xef\xbf\xbf',
                      r'\xf0\x90\x80\x80\xf4\x8f\xbf\xbf', r'\xc3\xa9\xe4\xb8\xad\xf0\x9f\x98\x80',
                      r'\xf4\x8f\xba\x80\xff\xf4\x8f\xbb\xbf', r'\xe2\xc3\xa9\xe4\xb8',
                      r'\xc0\xaf\xe0\x80\x80\xf0\x80\x80\x80', r'\xed\xa0\x80\xf4\x90\x80\x80',
                      r'中\xff\xc3\xa9\x80\xf0\x9f\x98', r'\xc2'):
            yield [*mode, 'BEGIN { x="'+value+r'"; print length(x),match(x,/^.$/),index(x"Z","Z"); '
                   r'print match(x"Z",/Z/),RSTART,RLENGTH; y=x; print gsub(/./,"[&]",y),y; '
                   r'print gsub(/�/,"!",x),x }'], b""
        yield [*mode, r'BEGIN { x="\xff\xc3" "\xa9\xe4\xb8\xad" "\xf0\x9f\x98\x80"; '
               r'print match(x,/中😀/),RSTART,RLENGTH,substr(x,RSTART,RLENGTH); '
               r'print index(x,"中"),index("Zé","\xc3\xa9"),gsub(/é/,"!",x),x }'], b""
        yield [*mode, r'BEGIN { x="\xef\xbf\xbd\xff"; print split("A"x"B",a,"�"),a[1],a[2]; '
               r'print split("A"x"B",b,/�/),b[1],b[2],b[3] }'], b""
        yield [*mode, r'BEGIN { x="\xc3\xa9\u10FEFF\xff"; print match(x,"\u10FEFF"),RSTART,RLENGTH; '
               r'print match("é","\xc3\xa9"),RLENGTH,gsub(/�/,"!",x),x }'], b""
        yield [*mode, r'BEGIN { x="\xef\xbf\xbd\xff"; print split(x,a,"\xef\xbf\xbd"),a[1],a[2]; '
               r'print split(x,b,"\xef" "\xbf\xbd"),b[1],b[2] }'], b""
        yield [*mode, r'BEGIN { x="\xc3\xa9"; y="\xc3" "\xa9"; print x=="é", y=="é", x==y, '
               r'index("Zé","\xa9"),index(x,"\xa9"),match("é",y),RLENGTH }'], b""
        for value in (r'"\u10FEFF"', r'"\u10FE80"', r'"\xff"', r'"\u10FF00"', 'sprintf("%c",1113855)'):
            yield [*mode, 'BEGIN { x='+value+'; print x; print x > "/dev/stderr"; '
                   'print length(x), index(x"z","z"), substr(x,1,1), sprintf("%c",x) }'], b""
        yield [*mode, r'{ printf "%s%s%s", $0, "\u10FEFF", "\xff"; print "\u10FEFF" $0 > "/dev/stderr" }'], b"\xff\n"
        yield [*mode, r'BEGIN { x="\u10FEFF"; print match(x"Z",/Z/), RSTART, RLENGTH, match(x,/^.$/),gsub(/./,"!",x),x }'], b""
        yield [*mode, r'BEGIN { x="\u10FEFF"; print split(x"Z",a,/./),a[1],a[2] }'], b""
        yield [*mode, r'BEGIN { x="中\xff"; print substr(x,1,3)=="中" }'], b""
        yield [*mode, r'BEGIN { x="\u10FEFF"; print match(x,/./),RLENGTH,x; print gsub(/./,"-&-",x), x }'], b""
        yield [*mode, r'BEGIN { x="\u10FEFF"; y="\xff"; print x==y, match(x,x), match(y,x), index(x,y), length(x y) }'], b""
    yield ["-c", r'BEGIN { printf "%c",1113855 > "/dev/stderr"; printf "%c",1113855 }'], b""
    yield ["-c", r'BEGIN { x=sprintf("%c",1113855); printf "[%3.1s]",x; print x=="\u10FEFF",length("X"x"Y"),substr("X"x"Y",2,1) }'], b""
    yield ["-c", r'BEGIN { x="\u10FEFF"; print split(x "Z",a,""),a[1],a[2] }'], b""


def invalid_patterns():
    for mode in ([], ["-c"]):
        # The wrapper supplies ')' at end of input, never at a bad byte.
        for atom in (rb'\t', rb'\x20', rb'\051', b'!', b')', b'*', rb'\x2A', b'a'):
            for suffix in (b'', b'\xff'):
                yield [*mode, '{ print match("x",$0) }'], b'[' + atom + b'-' + suffix + b'\n'
        # Only operators outside the class are syntax. Descending ranges
        # and invalid names inside the class still precede a bad byte.
        for pattern in (*CLASS_PATTERNS, b'[[:alnum:]]{1001}', b'[[:alpha:]](?=)',
                        rb'[\x61-\x41]', rb'[\d--\x20]', b'[[:nope:]]'):
            yield [*mode, '{ print match("x",$0) }'], pattern+b'\xff\n'
        # A malformed byte inside a closed property is reported only up
        # to '}'. Without '}', the diagnostic reaches the wrapper's ')'.
        for pattern in (
            rb'[\PL-\x20]' + b'\xff', rb'[\P{Lu}-\x20]' + b'\xff',
            rb'[\pL--\x20]', rb'[\P{Lu}--\x20]', rb'[\pL-\xZZ]', rb'[x-\pL]',
            rb'[\p', rb'[\P]', rb'[\p{Lu]', rb'[\P{^}]', rb'[\p{}]', rb'[\p0]',
            b'[\\p\x80-L]', b'[\\P{Lu\x80tail}]\xff', b'[\\p{\xff}]', b'[\\p{L\x80tail]',
        ):
            yield [*mode, '{ print match("x",$0) }'], pattern+b'\n'
        # Compare whichever failure is reached first. The invalid UTF-8
        # span ends at the closing \E only inside a quoted literal.
        for pattern in (
            r'\\q\xff', r'\\y\x80', r'\\1\xff', r'[\\q]\xff', r'\xff\\q',
            r'*\xff', r'+?\xff', r'?\x80', r'a|*\xff', r'(?:*\xff', r'a**\xff', r'a+?*\xff',
            r'\xff*', r'\\*\xff', r'[*]\xff', r'a*?\xff', r'\\d\xff', r'\\12\xff',
            r'\\Q\xff\\E', r'\\Qfoo\xfftail\\Eafter', r'\\Q\xff\\E\\q',
            r'\\Q*\\E\xff', r'\\Q\\q\xff\\E', r'\\Qfoo\xff', r'\\\\Q\xff\\E',
            r'\\Q\\E*\xff', r'\\Q\\q\\E\\Q\xfftail\\E', r'[\\Q\xff\\E]',
            r'\\q', r'*',
        ):
            yield [*mode, 'BEGIN { r="'+pattern+'"; print match("*",r) }'], b''
        # Pass raw patterns through stdin to avoid the AWK string lexer's
        # own escapes. Check both error priority and the exact error span.
        for pattern in (
            b'{2}', b'{0,}?', b'a|{1,3}', b'a{3,2}?', b'a{1001}', b'a{0,1001}',
            b'a{999999999999999999999}', b'a+?{2}?', b'a{2}{3}', b'a{2,}?*',
            b'a{01}', b'a{2,03}', b'a{2,', b'a{1000}', b'[{2}]', rb'\{2}',
            rb'\xG0', rb'\x0G', rb'\xG', rb'\x', rb'\x{}', rb'\x{110000}',
            rb'\x{12z}', rb'\x{10ffff}', rb'\x{2', rb'\x20', rb'[\xGG]',
            rb'\Q\xZZ\E', rb'\x{41}**', rb'\\xGG',
            rb'[a-\x00]', rb'[a-\x{41}]', rb'[a-\x61]', rb'[a-\xG0]',
            b'(?=', b'(?!', b'(?P', b'(?i-mZ', b'(?i--', b'(?-:', b'(?i-)',
            b'(?i)*', b'a(?i)*', b'(?im-sU:*', b'(?P<n>*', b'(?<n>+',
            b'(?P<bad-name>', b'(?<>', b'(?<_1>a)', b'(?<no-end',
            b'(?<name\x80tail>', b'(?P<bad-\x80>', b'(?\x80=', b'\x80{1001}',
        ):
            yield [*mode, '{ print "before"; print match("x",$0) }'], pattern+b'\xff!\n'
        for program in (
            r'BEGIN { x="\xff"; y="\x80"; print match(x,y) }',
            r'BEGIN { print "before"; print "abc" ~ "a\xff"; print "after" }',
            r'BEGIN { print "abc" !~ "\xc0\xafA" }',
            r'BEGIN { x="ab"; print sub("x\xc3","!",x) }',
            r'BEGIN { x="ab"; print gsub("\xed\xa0\x80","!",x) }',
            r'BEGIN { print match("", "\xf4\x90\x80\x80") }',
            r'BEGIN { print match("", "[\xff]") }',
            r'BEGIN { print match("", "\n\xff\t\r\x7f\x01") }',
            r'BEGIN { print match("", "\u10FEFF\xff") }',
            r'BEGIN { print match("", "\xff\u10FEFF") }',
            r'BEGIN { print match("", "�\x80中") }',
            r'BEGIN { print match("", "\xff[") }',
            # Go quotes unassigned and noncharacter code points, but
            # preserves printable letters, combining marks, and emoji.
            r'BEGIN { print match("", "\u0378\xff") }',
            r'BEGIN { print match("", "\uffff\xff") }',
            r'BEGIN { print match("", "\xff\u0001fffe") }',
            r'BEGIN { print match("", "Ά中e\u0301😀\xff") }',
            r'BEGIN { print match("", "\u0377\xff\ufffd") }',
            r'BEGIN { print match("", "\xff\u200B\u200D\uFEFF") }',
            r'BEGIN { print match("", "\x00\t\x07\\\x84\u10FEFF") }',
            r'BEGIN { print match("", "\\8\xff") }',
            r'BEGIN { print split("abc",a,"x\xff") }',
            r'BEGIN { FS="x\xff" }',
            r'BEGIN { RS="x\xff" }',
        ):
            yield [*mode, program], b''
        yield [*mode, '-v', r're=x\xff', r'BEGIN { print match("abc",re) }'], b''
        yield [*mode, '{ print match($1,$2) }'], b'a b\x80\n'


def run(app, args, data, work):
    p = subprocess.run([app, *args], cwd=work, input=data, capture_output=True, timeout=5)
    return p.returncode, p.stdout, p.stderr


def check(candidate, reference):
    failures = 0
    total = 0
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        for args, data in cases():
            code, out, err = run(reference, args, data, work)
            if code or not out:
                raise ValueError((args, code, out, err))
            for to_file in (False, True):
                path = work / f"stream-{total}"
                opts = ["--bytes-to", path] if to_file else []
                result = run(candidate, [*opts, *args], data, work)
                expected = (0, b"" if to_file else out, err)
                total += 1
                if result != expected or (to_file and (not path.exists() or path.read_bytes() != out)):
                    print(args, to_file, expected, result)
                    failures += 1
        # Failure is immediate. Compare stderr as bytes, including the
        # offending suffix, and preserve any stdout preceding the error.
        for args, data in invalid_patterns():
            expected = run(reference, args, data, work)
            if expected[0] != 1 or not expected[2].startswith(b'invalid regex "'):
                raise ValueError((args, expected))
            actual = run(candidate, args, data, work)
            total += 1
            if expected != actual:
                print(args, expected, actual)
                failures += 1
    if total != 560:
        raise ValueError("incomplete Unicode probes")
    print(total-failures, "/", total)
    return int(bool(failures))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("reference", type=Path)
    args = parser.parse_args()
    raise SystemExit(check(args.candidate.resolve(), args.reference.resolve()))
