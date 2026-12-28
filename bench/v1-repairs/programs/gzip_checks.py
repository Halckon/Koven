"""Check native gzip stdout on small, valid inputs without a host I/O adapter."""
import argparse
import gzip
import os
from pathlib import Path
import subprocess
import tempfile

BINARY = bytes(range(256))
TEXT = b"no final newline"
ENV = {k: v for k, v in os.environ.items() if k not in ("GZIP", "PIGZ")}


def check(result, expected):
    if (result.returncode, result.stdout, result.stderr) != (0, expected, b""):
        raise ValueError((result.args, result.returncode, result.stdout[:40], result.stderr[:160]))


def stream(exe, work, data, *args, expected=None):
    result = subprocess.run([exe, *args], cwd=work, env=ENV, input=data, capture_output=True, timeout=5)
    if expected is None:
        # Encoders may differ in metadata and block layout. Compare the payload.
        if not result.stdout.startswith(b"\x1f\x8b") or gzip.decompress(result.stdout) != data:
            raise ValueError((result.args, result.returncode, "bad gzip output", result.stderr[:160]))
        expected = result.stdout
    check(result, expected)


def pipeline(encoder, decoder, work):
    with (work / "input").open("rb") as source:
        with subprocess.Popen([encoder, "-c"], cwd=work, env=ENV, stdin=source,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE) as proc:
            try:
                out = subprocess.run([decoder, "-d", "-c"], cwd=work, env=ENV, stdin=proc.stdout,
                                     capture_output=True, timeout=5)
                proc.stdout.close()
                proc.wait(timeout=5)
                errors = proc.stderr.read()
                if proc.returncode or errors:
                    raise ValueError((encoder, proc.returncode, errors[:160]))
                check(out, BINARY)
            finally:
                if proc.poll() is None:
                    proc.kill()


def verify(exe, reference):
    with tempfile.TemporaryDirectory() as folder:
        work = Path(folder)
        for data in (BINARY, TEXT, b""):
            stream(exe, work, data, "-c")
            stream(exe, work, gzip.compress(data, mtime=0), "-d", "-c", expected=data)
        member = gzip.compress(BINARY, mtime=0)
        archive = member + gzip.compress(TEXT, mtime=0)
        stream(exe, work, archive, "-d", expected=BINARY + TEXT)
        stream(exe, work, archive, "-t", expected=b"")

        # Explicit destinations and implicit file output must keep stdout empty.
        (work / "input").write_bytes(BINARY)
        stream(exe, work, b"", "input", expected=b"")
        if gzip.decompress((work / "input.gz").read_bytes()) != BINARY:
            raise ValueError("wrong derived file")
        stream(exe, work, member, "-d", "--bytes-to", "single", expected=b"")
        stream(exe, work, b"", "-d", "--bytes-to", "both", "input.gz", "input.gz", expected=b"")
        if (work / "single").read_bytes() != BINARY or (work / "both").read_bytes() != BINARY * 2:
            raise ValueError("wrong --bytes-to output")
        print(exe, "11 direct checks passed")
        if reference:
            pipeline(exe, reference, work)
            pipeline(reference, exe, work)
            print(exe, "2 upstream pipes passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("minigzip", type=Path, help="gzip.minigzip entry")
    parser.add_argument("pigz", type=Path, help="gzip.run entry")
    parser.add_argument("--upstream", type=Path, help="also pipe to and from bin/minigzip and pigz/pigz")
    args = parser.parse_args()
    root = args.upstream.resolve() if args.upstream else None
    verify(args.minigzip.resolve(), root and root / "bin/minigzip")
    verify(args.pigz.resolve(), root and root / "pigz/pigz")
