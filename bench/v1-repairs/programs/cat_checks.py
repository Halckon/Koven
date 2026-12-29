"""Direct cat differentials against sbase. These are not upstream tests."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile

from cli_matrix import cases, fixtures


PREFIX = b"preserve\0\xff\r\n"


def extended():
    for flags in ([], ["-u"], ["-uu", "-"], ["--", "-file"], ["--", "-u"], ["-u-"],
                  ["--u"], ["-v"], ["--", "-", "-"], ["", "-"], [".", "b"],
                  ["missing", "raw", "missing", "-", "a"], ["raw", "raw", "-"],
                  ["raw", "-", "-", "-file"], ["many", "a", "b", "-"]):
        for data in (b"", b"\xf0\x90", b"\0a\r\n\x01\xfe\xff", "龙😀\n".encode()):
            yield flags, data


def streams(files):
    a, b, raw, full = (files[k] for k in ("a", "b", "raw", "all"))
    missing = b"cat: open missing: No such file or directory\n"
    directory = b"cat: read folder: Is a directory\n"
    yield [], full, "pipe", (0, full, b"")
    yield ["raw", "-", "b", "all", "-"], full, "pipe", (0, raw+full+b+full, b"")
    yield ["--", "-dash"], b"", "pipe", (0, files["-dash"], b"")
    yield ["a", "raw", "-", "b"], full, "append", (0, PREFIX+a+raw+full+b, b"")
    yield ["empty"], b"", "append", (0, PREFIX, b"")
    yield ["a", "missing", "raw"], b"", "pipe", (1, a+raw, missing)
    yield ["raw", "folder", "b"], b"", "pipe", (1, raw+b, directory)
    yield ["raw", "missing", "a", "folder", "b"], b"", "merge", (1, raw+missing+a+directory+b, b"")
    yield ["a", "missing", "-", "b"], raw, "append-merge", (1, PREFIX+a+missing+raw+b, b"")
    yield ["-n"], b"", "pipe", (1, b"", b"usage: cat [-u] [file ...]\n")
    yield ["large", "raw", "all"], b"", "pipe", (0, files["large"]+raw+full, b"")


def run(exe, root, flags, data, mode="pipe"):
    def invoke(stdout):
        stderr = subprocess.STDOUT if mode.endswith("merge") else subprocess.PIPE
        return subprocess.run(["cat", *flags], executable=exe, cwd=root, input=data,
                              stdout=stdout, stderr=stderr, timeout=30)

    if mode.startswith("append"):
        dest = root / "existing"
        dest.write_bytes(PREFIX)
        with dest.open("ab") as stream:
            proc = invoke(stream)
        out = dest.read_bytes()
        dest.unlink()
    else:
        proc = invoke(subprocess.PIPE)
        out = proc.stdout
    if proc.returncode < 0:
        raise ValueError((exe, flags, proc.returncode))
    return proc.returncode, out, proc.stderr or b""


def check(candidate, reference, label, files, rows, count):
    failures = 0
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        (root / "folder").mkdir()
        for name, data in files.items():
            (root / name).write_bytes(data)
        rows = list(rows)
        if len(rows) != count:
            raise ValueError((label, len(rows), count))
        for index, row in enumerate(rows):
            flags, data, *options = row
            mode, expected = options or ("pipe", None)
            want = run(reference, root, flags, data, mode)
            if expected is not None and want != expected:
                raise ValueError(("unexpected reference", label, index, flags, mode))
            got = run(candidate, root, flags, data, mode)
            if got != want:
                fields = ["status", "stdout", "stderr"]
                print(label, index, flags, mode, [k for k, a, b in zip(fields, got, want) if a != b])
                failures += 1
            if {p.name: p.read_bytes() for p in root.iterdir() if p.is_file()} != files:
                raise ValueError(("unexpected file effects", label, index, flags))
    print(label, count-failures, "/", count)
    return failures


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("reference", type=Path)
    args = parser.parse_args()
    candidate, reference = args.candidate.resolve(), args.reference.resolve()
    os.environ["LC_ALL"] = "C"
    matrix = ((flags, data) for name, flags, data in cases() if name == "cat")
    full = bytes(range(256))
    files = fixtures()
    extra = {"a": b"a\nb\n", "b": b"z\n", "-file": b"a b\n", "-u": b"-u",
             "raw": full, "many": full*1025}
    failed = check(candidate, reference, "matrix", files, matrix, 33)
    failed += check(candidate, reference, "extended", extra, extended(), 60)
    files.update({"all": full, "large": full*1024+b"\0\xff", "-dash": b"\0\xffno LF"})
    failed += check(candidate, reference, "streams", files, streams(files), 11)
    raise SystemExit(int(bool(failed)))
