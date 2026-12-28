"""Compare byte streams against sbase sort and GoAWK."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import tempfile


def cases():
    for data in (b"", b"b\na\n", b"z\0a\nb\n", b"z\xff\na\x80\n", b"a\x80\nz\xff\n",
                 b"\xfe\n\xff\n\xfe\n", "中\nA\nß\n".encode(), b"a\xfe\nz\n\x80"):
        for opt in ([], ["-r"], ["-u"]):
            yield "sort", opt, data
    for opt in (["-c"], ["-C"], ["-cu"]):
        yield "sort", opt, b"z\nb\xfe\n"
    for data in (b"", b"a\0b\n", b"\xfe\n", b"a\x80\nz\xff\n",
                 b"alpha\n\xff\nomega\n", "ß中\n".encode()):
        for prog in ('{ print }', '{ printf "%s", $0 }', '{ print > "/dev/stderr" }',
                     '{ print; print > "/dev/stderr" }'):
            yield "goawk", [prog], data
        yield "goawk", ["-N", "crlf", "{ print }"], data
    for prog in ('BEGIN { printf "%c", 255 }', 'BEGIN { printf "%c", 0 }',
                 '{ print substr($0,1,1) }'):
        yield "goawk", [prog], "中\n".encode()


def capture(exe, args, data, root):
    # The reference includes argv[0] in its diagnostics.
    p = subprocess.run([exe.name, *args], executable=exe, cwd=root, env=dict(os.environ, LC_ALL="C"),
                       input=data, capture_output=True, timeout=5)
    return p.returncode, p.stdout, p.stderr


def digest(data):
    return sha256(data).hexdigest()

def oracle(name, args, data):
    if name == "sort":
        if args and args[0] in ("-c", "-C", "-cu"):
            err = b"" if args == ["-C"] else b"sort: disorder <stdin>: b\xfe\n"
            return 1, b"", err
        lines = data.splitlines()
        ordered = sorted(set(lines) if "-u" in args else lines, reverse="-r" in args)
        return 0, b"".join(line+b"\n" for line in ordered), b""
    if args[0] == "-N":
        return 0, data.replace(b"\n", b"\r\n"), b""
    stdout, stderr = {
        "{ print }": (data, b""),
        '{ printf "%s", $0 }': (data.replace(b"\n", b""), b""),
        '{ print > "/dev/stderr" }': (b"", data),
        '{ print; print > "/dev/stderr" }': (data, data),
        'BEGIN { printf "%c", 255 }': (b"\xff", b""),
        'BEGIN { printf "%c", 0 }': (b"\0", b""),
        "{ print substr($0,1,1) }": (data[:1]+b"\n", b""),
    }[args[0]]
    return 0, stdout, stderr


def check(programs, refs, root):
    rows = []
    for name, args, data in cases():
        expected = oracle(name, args, data)
        if refs and capture(refs[name], args, data, root) != expected:
            raise ValueError(("upstream", name, args, data))
        actual = capture(programs[name], args, data, root)
        if expected != actual:
            print(name, args, data, expected, actual)
        rows.append(dict(program=name, args=args, input=digest(data), match=expected == actual,
                         status=actual[0], stdout=digest(actual[1]), stderr=digest(actual[2])))
    return rows


def check_outputs(programs, refs, root):
    # File names are UTF-8 even when the row contains arbitrary bytes.
    for name in ("x" + chr(0x10FEFF), "中文"):
        src = root / name
        src.write_bytes(b"z\na\xff\n")
        args = ["-c", name]
        expected = (1, b"", b"sort: disorder " + name.encode() + b": a\xff\n")
        if refs and capture(refs["sort"], args, b"", root) != expected:
            raise ValueError(expected)
        if capture(programs["sort"], args, b"", root) != expected:
            raise ValueError(("sort diagnosis", name))
    for group in (programs, refs):
        if group and capture(group["sort"], ["-o", ""], b"x\xff\n", root) != (
                1, b"", b"sort: fopen : No such file or directory\n"):
            raise ValueError("empty sort output path")
        if not group:
            continue
        for flags, code in ((["-c", "-o", ""], 0), (["-o", "", "missing"], 2),
                            (["-o", "", "-o", "last"], 0)):
            status, out, err = capture(group["sort"], flags, b"a\nz\n", root)
            if status != code or out or bool(err) != bool(code):
                raise ValueError(("sort output order", flags, status, out, err))
        if (root/"last").read_bytes() != b"a\nz\n":
            raise ValueError("last -o did not win")
        (root/"last").unlink()
    for name, args in (("sort", []), ("goawk", ["{ print }"])):
        data = b"x\xff\n\x80z\n"
        expected = oracle(name, args, data)
        out = root / (name + ".raw")
        result = capture(programs[name], ["--bytes-to", str(out), *args], data, root)
        if expected[0] or result != (0, b"", b"") or out.read_bytes() != expected[1]:
            raise ValueError(("file relay", name, result))
        code, stdout, stderr = capture(programs[name], ["--bytes-to", "", *args], data, root)
        if code != (2 if name == "sort" else 1) or stdout or not stderr:
            raise ValueError(("empty output path", name, code, stdout, stderr))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--upstream", type=Path)
    for key in ("sort", "goawk", "receipt"):
        parser.add_argument(key, type=Path)
    opts = parser.parse_args()
    src = opts.upstream.resolve() if opts.upstream else None
    refs = {"sort": src/"sbase/sort", "goawk": src/"bin/goawk"} if src else None
    programs = {"sort": opts.sort.resolve(), "goawk": opts.goawk.resolve()}
    with tempfile.TemporaryDirectory() as folder:
        rows = check(programs, refs, Path(folder))
        check_outputs(programs, refs, Path(folder))
    opts.receipt.write_text(json.dumps(rows, indent=2))
    if len(rows) != 60:
        raise ValueError("incomplete sort or GoAWK probes")
    print(sum(row["match"] for row in rows), "/", len(rows))
    raise SystemExit(int(not all(row["match"] for row in rows)))
