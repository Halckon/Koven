"""One client must make progress while another keeps a request unfinished."""
from http.client import HTTPResponse
from pathlib import Path
import socket
import sys
import tempfile

from services import ephemeral, server


def body(sock, expect):
    with HTTPResponse(sock) as response:
        response.begin()
        got = response.read()
        if response.status != 200 or got != expect:
            raise ValueError((response.status, got, expect))


def check(exe, reference, root):
    port = ephemeral() if reference else None
    args = ([exe, "-l", f"http://127.0.0.1:{port}", "-d", root, "-v", "0"]
            if reference else [exe, "static", "--serve"])
    request = b"GET /a.txt HTTP/1.1\r\nHost: localhost\r\n\r\n"
    other = b"GET /b.txt HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n"
    with server(args, root, port) as first:
        first.sendall(request)
        body(first, b"first")
        # A completed response guarantees this connection was accepted first.
        # Keep it open across each request. The timeout is a hang guard, not a speed test.
        for prefix, suffix in (
            (b"", request),
            (request[:-3], request[-3:]),
            (request[:-2] + b"Content-Length: 4\r\n\r\n12", b"34"),
            (request[:-2] + b"Transfer-Encoding: chunked\r\n\r\n4\r\n12", b"34\r\n0\r\n\r\n"),
        ):
            first.sendall(prefix)
            with socket.create_connection(first.getpeername(), timeout=4) as second:
                second.sendall(other)
                body(second, b"second")
            first.sendall(suffix)
            body(first, b"first")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        (root / "a.txt").write_bytes(b"first")
        (root / "b.txt").write_bytes(b"second")
        for app, ref in [(sys.argv[2], True), (sys.argv[1], False)]:
            check(Path(app).resolve(), ref, root)
            print(app, "4/4", flush=True)
