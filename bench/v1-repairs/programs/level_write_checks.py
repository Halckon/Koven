"""Validate the private script boundary and compare physical records independently."""
import json
import os
from pathlib import Path
import struct
import sys
import tempfile

from level_recovery import reject
from level_roundtrip import digest, run
from projects import log_record, physical_record


def valid():
    yield "empty", b"", b""
    yield "blank", b"\n\n", b""
    yield ("mixed", b"\r\nP=\r\nD\r\n\r\n\nP00FF=Fe0a\nD00fF",
           log_record(1, b"\x01\0\0\0\0", 2) +
           log_record(3, b"\x01\x02\0\xff\x02\xfe\n\0\x02\0\xff", 2))
    yield ("counts", b"D00\n"*301+b"\nD",
           log_record(1, b"\0\x01\0"*301, 301) + log_record(302, b"\0\0", 1))
    # An empty FIRST is valid at exactly seven spare bytes. At six or
    # fewer the trailer must be zero-filled instead.
    second = struct.pack("<QI", 2, 1)+b"\0\0"
    for spare in range(10):
        n = 32768-7-12-1-1-3-spare
        size = bytes([128 | (n & 127), 128 | ((n >> 7) & 127), n >> 14])
        first = log_record(1, b"\x01\0"+size+b"a"*n, 1)
        if spare < 7:
            rest = bytes(spare)+physical_record(1, second)
        else:
            rest = physical_record(2, second[:spare-7])+physical_record(4, second[spare-7:])
        yield f"spare-{spare}", b"P="+b"61"*n+b"\n\nD\n", first+rest


def check(writer, receipt):
    rows = {}
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        source, dest = root/"script", root/"000001.log"
        for name, data, want in valid():
            source.write_bytes(data)
            if run(writer, source, dest) or dest.read_bytes() != want or source.read_bytes() != data:
                raise ValueError((name, "wrong bytes"))
            rows[name] = dict(input=digest(data), output=digest(want))
            dest.unlink()
        bad = [b"P", b"P0=", b"P=0", b"P==", b"P=g3", b"D=", b"D00=", b"X", b"D\x80\x80", b"P=00\n\nDxx"]
        for data in bad:
            source.write_bytes(data)
            reject(writer, source, dest)
            if dest.exists() or source.read_bytes() != data:
                raise ValueError("invalid batch changed files")
        source.write_bytes(b"P=\n")
        reject(writer, source, source)
        dest.write_bytes(b"old")
        reject(writer, source, dest)
        if dest.read_bytes() != b"old" or source.read_bytes() != b"P=\n":
            raise ValueError("existing output changed")
        dest.unlink()
        dest.symlink_to("missing")
        reject(writer, source, dest)
        if not dest.is_symlink() or dest.exists():
            raise ValueError("dangling link was followed")
        dest.unlink()
        os.mkfifo(dest)
        reject(writer, source, dest)
        # The alternate spelling must never block on a case-insensitive host.
        reject(writer, source, root/"000001.LOG")
        dest.unlink()
        reject(writer, source, root)
    if len(rows) != 14 or len(bad) != 10:
        raise ValueError("incomplete writer controls")
    receipt.write_text(json.dumps(rows, sort_keys=True, indent=2)+"\n")
    print("LevelDB: 14 frame checks, 10 malformed scripts, 6 output guards")


if __name__ == "__main__":
    check(*(Path(arg).resolve() for arg in sys.argv[1:]))
