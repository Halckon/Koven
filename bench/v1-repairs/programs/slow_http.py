"""Loopback checks for slow response readers, write deadlines and pipelined requests."""
import argparse
from pathlib import Path
import socket
import tempfile
import time

from services import ephemeral, server


BIG = bytes(range(256)) * 32768 + b"\xffend\0"
SMALL = b"small\0\x80\n"


def request(name, extra=b"", method=b"GET"):
    return method + b" /" + name + b" HTTP/1.1\r\nHost: localhost\r\n" + extra + b"\r\n"


def header(stream, status, length):
    line = stream.readline()
    if line.split()[1:2] != [str(status).encode()]:
        raise ValueError(("unexpected response", line[:80]))
    fields = {}
    while True:
        line = stream.readline()
        if line == b"\r\n":
            break
        key, value = line.split(b":", 1)
        fields[key.lower()] = value.strip()
    if int(fields[b"content-length"]) != length:
        raise ValueError(fields)
    return fields


def verify(stream, data):
    header(stream, 200, len(data))
    if stream.read(len(data)) != data:
        raise ValueError("wrong response bytes")


def fast(address):
    start = time.monotonic()
    with socket.create_connection(address, timeout=2) as peer, peer.makefile("rb") as stream:
        peer.sendall(request(b"small.txt", b"Connection: close\r\n"))
        verify(stream, SMALL)
    return time.monotonic() - start


def paused(exe, root, reference):
    port = ephemeral() if reference else None
    cmd = ([exe, "-l", f"http://127.0.0.1:{port}", "-d", root, "-v", "0"]
           if reference else [exe, "static", "--serve"])
    with server(cmd, root, port) as slow, slow.makefile("rb") as stream:
        slow.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 131072)
        slow.sendall(request(b"large.bin"))
        header(stream, 200, len(BIG))
        # The first body is still unread and exceeds the socket buffer.
        start = time.monotonic()
        delay = fast(slow.getpeername())
        print(exe.name, "second response while paused", round(delay, 4), flush=True)
        if not reference:
            # Cross both the three-second idle limit and a premature four-second
            # write cutoff. Leave time to drain the response on a Linux runner.
            time.sleep(max(0, 4.2 - (time.monotonic() - start)))
        if stream.read(len(BIG)) != BIG:
            raise ValueError("large response corrupted or lost")
        slow.sendall(request(b"small.txt"))
        verify(stream, SMALL)
        print(exe.name, "full body and keep-alive", len(BIG), flush=True)


def expect_eof(sock, stream):
    start = time.monotonic()
    sock.settimeout(1)
    if stream.read(1) or time.monotonic() - start > 1:
        raise ValueError("expected EOF within one second and no further response")


def pipeline(exe, root):
    with server([exe, "static", "--serve"], root) as sock, sock.makefile("rb") as stream:
        last = request(b"small.txt", b"Connection: close\r\n")
        sock.sendall(request(b"large.bin") + request(b"small.txt", method=b"HEAD") +
                     request(b"small.txt", b"Range: bytes=1-4\r\n") + last[:-3])
        verify(stream, BIG)
        header(stream, 200, len(SMALL))
        header(stream, 206, 4)
        if stream.read(4) != SMALL[1:5]:
            raise ValueError("range body")
        # Leave the write side open. Only the fourth request's close header
        # should stop the server from answering the valid fifth request.
        sock.sendall(last[-3:] + request(b"small.txt"))
        verify(stream, SMALL)
        expect_eof(sock, stream)


def half_close(exe, root):
    with server([exe, "static", "--serve"], root) as sock, sock.makefile("rb") as stream:
        sock.sendall(request(b"large.bin"))
        sock.shutdown(socket.SHUT_WR)
        verify(stream, BIG)
        expect_eof(sock, stream)


def deadlines(exe, root):
    with server([exe, "static", "--serve"], root) as slow, slow.makefile("rb") as stream:
        slow.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 131072)
        slow.sendall(request(b"large.bin"))
        header(stream, 200, len(BIG))
        start = time.monotonic()
        with socket.create_connection(slow.getpeername(), timeout=4) as idle:
            idle.sendall(b"GET /small.txt HTTP/1.1\r\nHost:")
            if idle.recv(1) or time.monotonic() - start < 2.9:
                raise ValueError("read idle deadline")
        partial = bytearray(stream.read(262144))
        # A little progress must not renew the five-second deadline for the body.
        time.sleep(max(0, 5.4 - (time.monotonic() - start)))
        # Bound the entire drain, including the final EOF. A per-recv timeout
        # alone could let a late close after a renewed write deadline pass.
        while True:
            remaining = start + 6 - time.monotonic()
            if remaining <= 0:
                raise TimeoutError("write deadline exceeded during drain")
            slow.settimeout(remaining)
            block = stream.read1(65536)
            if not block:
                break
            partial.extend(block)
        if time.monotonic() - start > 6:
            raise TimeoutError("late EOF after write deadline")
        if not (0 < len(partial) < len(BIG)) or not BIG.startswith(partial):
            raise ValueError(("expected a timed-out body prefix", len(partial)))
        fast(slow.getpeername())
        print("idle read and total write deadlines, prefix", len(partial), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("candidate", type=Path)
    parser.add_argument("reference", type=Path)
    args = parser.parse_args()
    app = args.candidate.resolve()
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        (root / "large.bin").write_bytes(BIG)
        (root / "small.txt").write_bytes(SMALL)
        paused(args.reference.resolve(), root, True)
        paused(app, root, False)
        pipeline(app, root)
        half_close(app, root)
        print("pipelined GET HEAD range close, separate half-close", flush=True)
        deadlines(app, root)
