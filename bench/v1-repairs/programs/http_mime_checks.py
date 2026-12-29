"""Check static Content-Type against Mongoose's built-ins on loopback."""
import argparse
from http.client import HTTPResponse
from pathlib import Path
import re
import tempfile

from services import ephemeral, server


def fixtures(root, source):
    # Enumerate the pinned built-ins, without copying their expected responses.
    text = (source / "src/http.c").read_text()
    table = text.split("s_known_types[] = {", 1)[1].split("};", 1)[0]
    extensions = re.findall(r'MG_C_STR\("([a-z0-9]+)"\), MG_C_STR', table)
    if len(set(extensions)) != 31:
        raise ValueError(("unexpected Mongoose MIME table", extensions))
    for ext in extensions + ["unknown"]:
        name = "test.asset." + ext
        (root / name).write_bytes(b"static\n")
        yield "GET", name, ""
    # Distinct stems avoid file name aliases on case-insensitive filesystems.
    for ext in ("JS", "Jpg", "HTML", "TGZ"):
        name = "upper." + ext
        (root / name).write_bytes(b"upper\n")
        yield "GET", name, ""
    # test/unit_test.c exercises the empty JS file and both gzip variants.
    data = source / "test/data"
    (root / "dredirgz").mkdir()
    for name in ("empty.js", "gzip.txt", "gzip.txt.gz", "dredirgz/index.html.gz"):
        (root / name).write_bytes((data / name).read_bytes())
    yield "GET", "empty.js", ""
    yield "GET", "gzip.txt", ""
    yield "GET", "gzip.txt", "Accept-Encoding: foo,gzip\r\n"
    yield "GET", "dredirgz/", "Accept-Encoding: gzip\r\n"
    # A compressed representation keeps the requested file's media type.
    (root / "archive.tgz.gz").write_bytes((root / "gzip.txt.gz").read_bytes())
    yield "GET", "archive.tgz", "Accept-Encoding: gzip\r\n"
    yield "HEAD", "test.asset.mov?x=.jpg", ""
    yield "GET", "test.asset.3gp", "Range: bytes=1-3\r\n"


def samples(sock, cases):
    rows = []
    for method, path, headers in cases:
        sock.sendall(f"{method} /{path} HTTP/1.1\r\nHost: localhost\r\n{headers}\r\n".encode())
        with HTTPResponse(sock, method=method) as reply:
            reply.begin()
            rows.append((reply.status, reply.getheader("Content-Type"), reply.getheader("Content-Encoding"),
                         int(reply.getheader("Content-Length")), reply.getheader("Content-Range"), reply.read()))
    return rows


def check(candidate, upstream):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        cases = list(fixtures(root, upstream / "mongoose"))
        port = ephemeral()
        # Disable template expansion so .html uses the static file handler.
        command = [upstream / "bin/mongoose", "-l", f"http://127.0.0.1:{port}", "-d", root, "-v", "0", "-S", ""]
        with server(command, root, port) as sock:
            expected = samples(sock, cases)
        with server([candidate, "static", "--ssi="], root) as sock:
            actual = samples(sock, cases)
    errors = 0
    for case, ref, result in zip(cases, expected, actual, strict=True):
        headers = case[2]
        status = 206 if "Range:" in headers else 200
        encoding = "gzip" if "Accept-Encoding:" in headers else None
        if ref[0] != status or not ref[1] or ref[2] != encoding or ref != result:
            print(case, ref, result)
            errors += 1
    print("static media types", len(cases) - errors, "/", len(cases))
    return int(bool(errors))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("upstream", type=Path)
    args = parser.parse_args()
    raise SystemExit(check(args.candidate.resolve(), args.upstream.resolve()))
