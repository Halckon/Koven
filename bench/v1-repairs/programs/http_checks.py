"""Compare a static file's conditional and byte-range responses on loopback."""
import argparse
from http.client import HTTPResponse
from pathlib import Path
import tempfile

from services import ephemeral, server


# Reuse each server's own validator. Mongoose uses mtime.size, while
# DirectoryEntry exposes only the size and the Koven server hashes content.
CASES = (
    ("GET", "bytes=1-3", "same", 304),
    ("GET", "bytes=99-", "same", 304),
    ("HEAD", "bytes=1-3", "same", 304),
    ("GET", "bytes=1-3", "stale", 206),
    ("GET", "bytes=99-", "stale", 416),
    ("GET", "bytes=1-3", "weak", 206),
    ("GET", "bytes=1-3", "wildcard", 206),
    ("GET", "bytes=", "stale", 200),
    ("GET", "bytes=-", "stale", 200),
    ("GET", "bytes=bad", "stale", 200),
    ("GET", "bytes=bad-bad", "stale", 200),
    ("GET", "bytes= 1 - 3", "stale", 206),
    ("GET", "bytes=\t1-\t3", "stale", 206),
    ("GET", "bytes=\u00a01-3", "stale", 206),
    # Only space and tab are padding. A trailing NBSP invalidates the
    # upper bound or prevents an otherwise valid ETag from matching.
    ("GET", "bytes=1-3\u00a0", "stale", 206),
    ("GET", "bytes=1-3\t", "stale", 206),
    ("GET", "bytes=1-3", "nbsp", 206),
    ("GET", "bytes=1-3", "tab", 304),
    ("GET", "bytes=2", "stale", 206),
    ("GET", "other, bytes=2-3", "stale", 206),
    ("GET", "bytes=0-18446744073709551616", "stale", 206),
    ("GET", "bytes=0000000000000000000000000001-3", "stale", 206),
    ("GET", "bytes=-3", "stale", 206),
    ("GET", "bytes=2-", "stale", 206),
    ("GET", "bytes=2-1", "stale", 416),
    ("HEAD", "bytes=1-3", "stale", 206),
    ("GET", "bytes=0-4294967296", "stale", 416),
    ("GET", "bytes=18446744073709551615-1", "stale", 416),
    ("GET", "bytes=18446744073709551616-", "stale", 200),
    ("GET", "bytes=bad-2", "stale", 206),
    ("GET", "bytes=1-bad", "stale", 206),
    ("GET", "bytes=bad", "same", 304),
)


def exchange(sock, method, headers=""):
    sock.sendall(f"{method} /a.txt HTTP/1.1\r\nHost: localhost\r\n{headers}\r\n".encode())
    with HTTPResponse(sock, method=method) as reply:
        reply.begin()
        # mg_http_reply pads the decimal length field on a 304.
        row = (reply.status, int(reply.getheader("Content-Length")), reply.getheader("Content-Range"),
               reply.getheader("Content-Type"), reply.read())
        return row, reply.getheader("Etag")


def samples(sock):
    initial, tag = exchange(sock, "GET")
    if not tag or initial[0] != 200 or initial[-1] != b"hello\n":
        raise ValueError(("initial response", initial, tag))
    validators = dict(same=tag, stale='"stale"', weak="W/" + tag, wildcard="*",
                      nbsp=tag + "\u00a0", tab=tag + "\t")
    rows = []
    for method, value, condition, status in CASES:
        headers = f"Range: {value}\r\nIf-None-Match: {validators[condition]}\r\n"
        row, current = exchange(sock, method, headers)
        if current != (None if row[0] == 304 else tag):
            raise ValueError(("unstable validator", method, value, condition, current))
        rows.append(row)
    return rows


def check(candidate, reference):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        (root / "a.txt").write_bytes(b"hello\n")
        port = ephemeral()
        with server([reference, "-l", f"http://127.0.0.1:{port}", "-d", root, "-v", "0"], root, port) as sock:
            expected = samples(sock)
        with server([candidate, "static"], root) as sock:
            actual = samples(sock)
    errors = 0
    for case, ref, result in zip(CASES, expected, actual, strict=True):
        if ref[0] != case[-1] or ref != result:
            print(case, ref, result)
            errors += 1
    print("conditional ranges", len(CASES) - errors, "/", len(CASES))
    return int(bool(errors))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("reference", type=Path)
    args = parser.parse_args()
    raise SystemExit(check(args.candidate.resolve(), args.reference.resolve()))
