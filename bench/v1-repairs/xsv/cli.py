"""flatten has no output option. Even rejected commands must preserve every file."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys
import tempfile


def cases():
    for target in ("new", "keep", "input"):
        for option in (["-o", target], ["--output", target], ["--output="+target],
                       ["-o"+target], ["-no"+target]):
            for source in ([], ["input"]):
                yield [*option, *source], 1
    for flags in (
        ["--help", "-o", "keep"], ["-w"], ["--format"], ["-c"], ["--separator"],
        ["--no-headers=2"], ["-d", "π"], ["-d", ""], ["-c", "-1"],
        ["--condense=not-a-number"], ["--condense=18446744073709551616"], ["-nn"],
        ["-c1", "-c2"], ["-s", "#", "--separator", ""], ["--delimter", "x"],
        ["--help", "input", "extra"], ["-s a", "input"], ["--help", "--help"],
    ):
        yield flags, 1
    for flags in (
        ["-h"], ["--help"], ["-n", "--help"], ["--help", "input"],
        ["-c", "+2"], ["-c", ""], ["-c2147483648"], ["--condense=18446744073709551615"],
        ["--", "-o"], ["-s", "--output"], ["--separator=-o"], ["--separator= X "],
    ):
        yield flags, 0


def protected():
    for args, status in cases():
        yield ["flatten", *args], status
    for target in ("new", "keep", "input"):
        for flags in (["--data-time", "bad"], ["--index-time", "9"],
                      ["--data-time", "bad", "--index-time", "9"],
                      ["--data-time", "10", "--index-time", "9"], ["-j", "-1"], ["-l", "-4"], ["--unknown"], ["-a", "-a"],
                      ["-d", "π"], ["-s", '"oops'], ["-c1"], ["--help"],
                      ["--no-header"], ["-j", "99999999999999999999"]):
            yield ["frequency", "-o", target, *flags], int(flags != ["--help"])


def run(app, args):
    with tempfile.TemporaryDirectory() as folder:
        root = Path(folder)
        initial = {"input": b"b,c\n1,\xff\n", "keep": b"keep\x00\xff", "-o": b"h\nv\n"}
        for file, raw in initial.items():
            (root/file).write_bytes(raw)
        p = subprocess.run([app, *args], cwd=root, input=b"h\nabc\nxyz\n",
                           capture_output=True, timeout=5)
        changed = initial != {f.name: f.read_bytes() for f in root.iterdir()}
        return p.returncode, p.stdout, p.stderr, changed


def check(candidate, reference, output):
    rows = []
    for args, status in protected():
        want = run(reference, args)
        if want[0] != status or bool(want[2]) != bool(status) or bool(want[1]) == bool(status) or want[3]:
            raise ValueError(("unexpected reference", args, want))
        got = run(candidate, args)
        if got != want:
            print(args, "expected", repr(want)[:120], "got", repr(got)[:120])
        rows.append(dict(args=args, status=status, match=want == got, changed=got[3],
                         stdout=sha256(want[1]).hexdigest(), stderr=sha256(want[2]).hexdigest()))
    output.write_text(json.dumps(rows, indent=2)+"\n")
    passed = sum(r['match'] for r in rows)
    print("protected CLI", passed, "/", len(rows), "changed", sum(r['changed'] for r in rows))
    return int(passed != len(rows) or len(rows) != 102)


if __name__ == "__main__":
    sys.exit(check(*(Path(p).resolve() for p in sys.argv[1:])))
