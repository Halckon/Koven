"""Compare GNU wc 9.12 option parsing, name lists and widths in the C locale."""
from collections import Counter
from contextlib import nullcontext
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

from cli_matrix import cases, fixtures


def commands():
    for name, args, data in cases():
        if name == "wc":
            yield "matrix", args, data
    data = b"one two\nthree\n"
    for name in ("lines", "words", "max-line-length", "chars", "bytes"):
        for i in range(1, len(name)+1):
            yield "long", ["--"+name[:i], "wide"], data
        for bad in ("--"+name[0]+"=", "--"+name+"=x"):
            yield "unexpected", [bad], data
    for short, long in zip("lwmcL", ("lines", "words", "chars", "bytes", "max-line-length")):
        for args in (["-"+short*3], ["-"+short, "--"+long], ["-"+short*2, "wide"],
                     ["-"+short, "--"+long, "wide", "a"]):
            yield "repeated", args, data
    for value in ("a", "", "au", "al", "alwa", "only", "n", "o", "nev", "unknown"):
        for args in (["--tot="+value, "wide", "a"], ["--total", value, "-cl"]):
            yield "total", args, data
    for args in (["--total=no", "--total=auto"], ["--total=auto", "--total=n"],
                 ["--to"], ["--t"], ["--f"], ["--fi="], ["--files0-from="],
                 ["--files0-from=", "extra"], ["--files0-from", ""],
                 ["--files0-from=missing"], ["--f=dir"], ["--files0-from=a/list"],
                 ["--f=names", "other"], ["-cc", "--fi", "list"], ["--files0-from=names", "--f=list"],
                 ["--total=always", "--f=empty"], ["--total=only", "--f=empty"]):
        yield "options", args, data
    for payload in (b"", b"a", b"a\0a\0", b"a\0\0wide\0", b"-\0", b"wide\0a\0",
                    b"missing\0", b"missing name\0", b"left\nright\0"):
        for args in (["--f=-"], ["--files0-from=-", "-c"]):
            yield "list", args, payload
    for name in ("", "dir", "dir/nested", "a/file", "a/", "a/sub/file", "./a/./file",
                 "missing name", "no\nfile", "end\n", "tab\tfile", "a'b", "x:y", "雪",
                 "left\nright", "tail\n", "a'b\nc", "raw name", "two\n\nlines"):
        for args in ([name], ["-c", name], ["-lw", "wide", name]):
            yield "files", args, data

    for args in (["--files0-from=dir", "--total=always"], ["--f=dir", "--total=only"],
                 ["--f=list name"], ["--f=list:name"]):
        yield "list-error", args, data
    for name in ("{", "}", "{}", "a'b!", "a'?", "a' ", "a\n'b", "a'\n'", "a'~", "x#y", "hi'{", "hi'}"):
        yield "quotes", [name], data
    # GNU sizes the columns before reading. A pipe contributes no stat size.
    yield "pipe-width", ["-c", "big", "-"], b"x"
    yield "pipe-width", ["-c", "-", "-"], b"x"*10000000
    # Repeated stdin operands affect width even when all but the first are at EOF.
    for flags in (["-c"], ["-cc"], ["-l"], ["-lw"], ["--total=always"], ["--total=never"]):
        yield "regular-stdin", [*flags, "-", "-"], b"x"*500000
    # Same data as a pipe above. GNU prints different column widths.
    for size in (499999, 10000000):
        for last in ("-", "a"):
            yield "regular-stdin", ["-c", "-", last], b"x"*size


def run(exe, args, data, cwd, regular, hint):
    source = cwd/"stdin"
    if regular:
        source.write_bytes(data)
    with (source.open("rb") if regular else nullcontext()) as stream:
        result = subprocess.run(["wc", *hint, *args], executable=exe, cwd=cwd,
                                stdin=stream, input=None if regular else data, capture_output=True,
                                timeout=8, env={"LC_ALL": "C", "PATH": "/usr/bin:/bin"})
    return [result.returncode, result.stdout.hex(), result.stderr.hex()]


def check(ref, app, out):
    if not subprocess.check_output([ref, "--version"]).startswith(b"wc (GNU coreutils) 9.12\n"):
        raise ValueError("GNU coreutils 9.12 required")
    files = dict(fixtures(), wide=b"a b\nc\n"*14, big=b"x"*9999999, list=b"wide\0a\0")
    files.update({s: b"test\n" for s in ("left\nright", "tail\n", "a'b\nc", "raw name", "two\n\nlines")})
    files.update({"list name": b"a\0\0wide\0", "list:name": b"\0", "a\n'b": b"ok\n"})
    rows = []
    with TemporaryDirectory(dir=out.parent) as tmp:
        cwd = Path(tmp)
        for name, contents in files.items():
            (cwd/name).write_bytes(contents)
        (cwd/"dir/nested").mkdir(parents=True)
        for group, args, data in commands():
            regular = group == "regular-stdin"
            hint = ["--regular-stdin"] if regular else []
            reference = run(ref, args, data, cwd, regular, [])
            # Without metadata Koven sizes stdin as a pipe. Accept only that
            # exact GNU output or full parity, never an arbitrary direct failure.
            pipe = run(ref, args, data, cwd, False, []) if regular else reference
            direct = run(app, args, data, cwd, regular, [])
            candidate = run(app, args, data, cwd, regular, hint) if hint else direct
            if reference[0] not in (0, 1) or pipe[0] != reference[0] or pipe[2] != reference[2]:
                raise ValueError((group, args, reference))
            rows.append(dict(group=group, args=args, hint=hint, stdin=sha256(data).hexdigest(), reference=reference,
                             direct=direct, candidate=candidate, match=reference == candidate,
                             direct_ok=direct in (reference, pipe)))
    out.write_text(json.dumps(rows, ensure_ascii=False, indent=2)+"\n")
    bad = [r for r in rows if not r["match"] or not r["direct_ok"]]
    print(Counter(r["group"] for r in rows), "total", len(rows), "unexpected", len(bad))
    print("without hints", sum(r["direct"] == r["reference"] for r in rows), "/", len(rows))
    keys = {(tuple(r["args"]), r["stdin"], tuple(r["hint"])) for r in rows}
    if bad or len(rows) != 244 or len(keys) != len(rows):
        raise ValueError("wc command differences or duplicate inputs")


if __name__ == "__main__":
    check(*(Path(p).resolve() for p in sys.argv[1:]))
