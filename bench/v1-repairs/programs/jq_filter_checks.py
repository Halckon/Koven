"""Defer filter file reads until option processing has succeeded."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory


def cases():
    for program in ("", "  ", "# only a comment"):
        yield ["-nc", program], b"", 3, b"Top-level program not given"
    for flag in ("-f", "--from-file"):
        for file in ("script", "-", "/dev/stdin"):
            for pair in ([flag, file], [file, flag]):
                yield ["-nc", *pair], b"42\n", 0, None
                yield ["-nc", *pair, "--arg", "x", "late"], b"42\n", 0, None
        yield ["-nc", flag], b"42\n", 2, b""
        # Both options refer to the same pipe. The named file consumes
        # it first, leaving an empty program and a compile error.
        for option in ("--slurpfile", "--rawfile"):
            yield ["-nc", flag, "/dev/stdin", option, "x", "/dev/stdin"], b"42\n", 3, b"Top-level program not given"
        for args in ([flag, "missing"], ["missing", flag]):
            yield ["-nc", *args, "--argjson", "x", "broken"], b"", 2, b"--argjson"


def check(ref, app, out):
    rows = []
    with TemporaryDirectory() as tmp:
        for name in ("script", "-"):
            (Path(tmp)/name).write_text("42\n")
        for args, stdin, status, reason in cases():
            results = []
            for exe in (ref, app):
                p = subprocess.run(["jq", *args], executable=exe, cwd=tmp,
                                   capture_output=True, input=stdin, timeout=5)
                results.append((p.returncode, p.stdout, p.stderr))
            def expected(result):
                if reason is None:
                    return result == (0, b"42\n", b"")
                return result[0] == status and not result[1] and bool(result[2]) and reason in result[2]
            if not expected(results[0]):
                raise ValueError((args, results[0]))
            rows.append(dict(args=args, codes=[r[0] for r in results], reject=reason is not None,
                             stdout=[sha256(r[1]).hexdigest() for r in results],
                             match=expected(results[1]), exact=results[0] == results[1]))
    if len(rows) != 37 or len({tuple(row["args"]) for row in rows}) != 37:
        raise ValueError("unexpected filter inventory")
    out.write_text(json.dumps(rows, indent=2) + "\n")
    print("filter order", sum(r["match"] for r in rows), "/", len(rows))
    return int(not all(r["match"] and r["exact"] for r in rows))


if __name__ == "__main__":
    sys.exit(check(*(Path(f).resolve() for f in sys.argv[1:])))
