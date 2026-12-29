"""Compare bounded jq 1.7.1 named files and filter files without host options."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory


def cases():
    # The first binding wins before any I/O, including for null and false.
    expr = '[$x,$ARGS.named,[inputs]]'
    for first in (["--arg", "x", "text"], ["--argjson", "x", "null"],
                  ["--argjson", "x", "false"], ["--rawfile", "x", "data"],
                  ["--slurpfile", "x", "data"]):
        for duplicate in (["--rawfile", "x", "missing"], ["--slurpfile", "x", "missing"],
                          ["--slurpfile", "x", "broken"], ["--argjson", "x", "broken"],
                          ["--rawfile", "x", "-"], ["--arg", "x", "later"]):
            yield "duplicate", ["-nc", *first, *duplicate, expr], b'1\n2\n'
    # Distinguish a file named "-" from a positional "-" supplied by stdin.
    for flag in ("--rawfile", "--slurpfile"):
        for path in ("-", "./-", "empty", "data", "with space", "utf8"):
            yield "file", ["-nc", flag, "x", path, expr, "-"], b'3\n4\n'
        yield "separate", ["-nc", flag, "x", "-", flag, "y", "data", '[$x,$y,$ARGS.named,[inputs]]'], b'1\n2\n'
    for flag in ("-f", "--from-file"):
        for path in ("-", "./-", "program"):
            yield "program", ["-c", flag, path, "-"], b'.,inputs\n'
    # Raw files contain one string even across jq's 4096-byte read boundary.
    for data in (b'\0a\0b\n', b'a\xffb', b'\xc0\x80', b'\xe2\x82',
                 b'\xe2\x82!', b'\xf0\x90a', b'\xed\xa0\x80', b'\xf4\x90\x80\x80',
                 b'\xf5\x80\x80\x80', b'\xe0\x80\x80', b'\xf0\x80\x80\x80'):
        yield "raw", ["-nc", "--rawfile", "x", "payload", "$x|explode"], data
        if b'\0' not in data:
            yield "quoted", ["-nc", "--slurpfile", "x", "payload", "$x"], b'"'+data+b'"\ntrue\n'
    for n in (4093, 4094, 4095, 4096):
        yield "boundary", ["-nc", "--rawfile", "x", "payload", "$x"], b'a'*n + "🌲雪".encode() + b'\n'


def check(reference, candidate, output):
    rows = []
    with TemporaryDirectory(dir=Path.cwd()) as folder:
        base = Path(folder)
        for name, data in {"data": b'1\n{"a":true}\n', "empty": b"", "broken": b"[",
                           "with space": '"雪"\n'.encode(), "utf8": b'"a\xffb"\n',
                           "program": b'.,inputs\n'}.items():
            (base / name).write_bytes(data)
        for group, args, dash in cases():
            (base / "-").write_bytes(dash)
            (base / "payload").write_bytes(dash)
            digests = []
            for app in (reference, candidate):
                p = subprocess.run([app, *args], input=b'7\n8\n', cwd=base,
                                   capture_output=True, timeout=5)
                if p.returncode < 0 or (app == reference and (p.returncode or p.stderr or not p.stdout)):
                    raise ValueError((group, args, p.returncode, p.stderr))
                digests.append([p.returncode, sha256(p.stdout).hexdigest(), sha256(p.stderr).hexdigest()])
            rows.append(dict(group=group, args=args, dash=sha256(dash).hexdigest(),
                             results=digests, match=digests[0] == digests[1]))
    if len(rows) != 75 or len({(row["dash"], tuple(row["args"])) for row in rows}) != len(rows):
        raise ValueError("incomplete file inventory")
    output.write_text(json.dumps(rows, indent=2) + "\n")
    print("jq files", sum(row["match"] for row in rows), "/", len(rows))
    return int(not all(row["match"] for row in rows))


if __name__ == "__main__":
    sys.exit(check(*(Path(x).resolve() for x in sys.argv[1:])))
