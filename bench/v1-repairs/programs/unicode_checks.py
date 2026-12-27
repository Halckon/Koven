"""Compare generated Unicode and raw octets, including AWK character operations."""
import argparse
from pathlib import Path
import subprocess
import tempfile


def cases():
    for mode in ([], ["-c"]):
        # A literal replacement character is not an invalid octet. A
        # regular expression sees both as the replacement character.
        for data in (b"A\xffB\n", "A�B\n".encode()):
            yield [*mode, 'BEGIN { FS="�" } { print NF }'], data
            yield [*mode, '{ print split($0,f,"�"), split($0,g,/�/) }'], data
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
    if total != 66:
        raise ValueError("incomplete Unicode probes")
    print(total-failures, "/", total)
    return int(bool(failures))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("reference", type=Path)
    args = parser.parse_args()
    raise SystemExit(check(args.candidate.resolve(), args.reference.resolve()))
