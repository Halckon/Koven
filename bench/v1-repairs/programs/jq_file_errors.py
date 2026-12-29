"""Check jq named-option failures separately from full stderr compatibility."""
from pathlib import Path
import json
import subprocess
import sys
from tempfile import TemporaryDirectory


def cases():
    # A malformed UTF-8 prefix must not swallow a forbidden JSON control
    # byte or hide an invalid escape. The filter must never run.
    for data in (b'"\xf0\x90\x01"', b'"\xe2\x00"', b'"\xe2\n"', b'"\xe2\t"', b'"\xf0\x90\\x"',
                 b'[1', b'invalid', b'1\n[', b'{"a":1}\n"unfinished'):
        yield ["--slurpfile", "x", "broken"], data
    for opt in ("--rawfile", "--slurpfile"):
        yield [opt, "x", "missing"], b''
        yield [opt, "x", "missing", "--arg", "x", "later"], b''
        # Even a duplicate still requires both option operands.
        yield ["--arg", "x", "first", opt, "x"], b''


def check(reference, candidate, output):
    rows = []
    with TemporaryDirectory(dir=Path.cwd()) as folder:
        for opts, data in cases():
            (Path(folder) / "broken").write_bytes(data)
            args = ["jq", "-nc", "42", *opts]
            outcomes = []
            for app in (reference, candidate):
                p = subprocess.run(args, executable=app, cwd=folder, capture_output=True,
                                   input=b'', timeout=5)
                if p.returncode < 0 or p.returncode >= 125:
                    raise ValueError((app, opts, p.returncode))
                outcomes.append((p.returncode, p.stdout, p.stderr))
            rejected = [status == 2 and not out and bool(err) for status, out, err in outcomes]
            if not rejected[0]:
                raise ValueError((opts, data, outcomes[0]))
            rows.append(dict(args=opts, data=data.hex(), codes=[a[0] for a in outcomes],
                             rejected=all(rejected), exact=outcomes[0] == outcomes[1]))
    if len(rows) != 15:
        raise ValueError("incomplete file error inventory")
    print("jq named option failures (status, empty stdout, diagnostic present)",
          sum(x["rejected"] for x in rows), "/", len(rows))
    print("including exact stderr", sum(x["exact"] for x in rows), "/", len(rows))
    output.write_text(json.dumps(rows, indent=2) + "\n")
    return int(not all(x["rejected"] and x["exact"] for x in rows))


if __name__ == "__main__":
    sys.exit(check(*(Path(x).resolve() for x in sys.argv[1:])))
