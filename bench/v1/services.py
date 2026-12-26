"""Exchange real requests on loopback only. No external endpoints or shared data."""
from contextlib import contextmanager
import http.client
from pathlib import Path
import select
import socket
import subprocess
import sys
import tempfile
import time

from baseline import build, REV, frozen
from check import sha256_file, write_json_atomic


@contextmanager
def server(command, root, port=None):
    one_shot = port is None and "--serve" not in command
    with subprocess.Popen(command, cwd=root, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as child:
        try:
            if port is None:
                if not select.select([child.stdout], [], [], 5)[0]:
                    raise TimeoutError("no listener address")
                address = child.stdout.readline()
                if not address:
                    raise RuntimeError(child.stderr.read())
                port = int(address)
            for _ in range(100):
                if child.poll() is not None:
                    raise RuntimeError(child.stderr.read())
                try:
                    client = socket.create_connection(("127.0.0.1", port), 1)
                    break
                except ConnectionRefusedError:
                    time.sleep(.02)
            else:
                raise TimeoutError("server not ready")
            with client:
                client.settimeout(3)
                yield client
            if one_shot and child.wait(timeout=5):
                raise RuntimeError(child.stderr.read())
        finally:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=2)
                except subprocess.TimeoutExpired:
                    child.kill()


def ephemeral():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def http_result(client, path):
    client.sendall(f"GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n".encode())
    reply = http.client.HTTPResponse(client)
    reply.begin()
    return reply.status, int(reply.getheader("Content-Length")), reply.read()


def main():
    work = Path(sys.argv[1]).resolve()
    up = work / "upstream"
    out = Path(tempfile.mkdtemp(dir=work, prefix="services-"))
    root = up / "rust-book/listings/ch21-web-server/listing-21-09"
    exe = out / "service"
    compiler = frozen(work)
    source = build(compiler,"service",exe)
    report = dict(revision=REV, compiler=sha256_file(compiler), driver=sha256_file(Path(__file__)),
                  source=source, binary=sha256_file(exe), cases={})
    for mode, path in [("web","/"), ("web","/missing"), ("static","/hello.html"),
                       ("static","/missing")]:
        port = 7878 if mode == "web" else ephemeral()
        ref = [up/"bin/web"] if mode == "web" else [
            up/"bin/mongoose","-l",f"http://127.0.0.1:{port}","-d",str(root),"-v","0"]
        with server(ref, root, port) as client:
            expected = http_result(client, path)
        with server([exe,mode], root) as client:
            got = http_result(client, path)
        report["cases"][mode+path] = dict(match=got==expected, reference=repr(expected),
            candidate=repr(got), binary=sha256_file(ref[0]))
    commands = [(b"put 20 0 60 3\r\nlow\r\n",1), (b"put 5 0 60 4\r\nhigh\r\n",1),
                (b"reserve\r\n",2), (b"delete 2\r\n",1), (b"reserve\r\n",2), (b"delete 1\r\n",1)]
    port = ephemeral()
    ref = up/"beanstalkd/beanstalkd"
    replies = []
    for argv, address in [([ref,"-l","127.0.0.1","-p",str(port)],port), ([exe,"jobs"],None)]:
        with server(argv, out, address) as client:
            with client.makefile("rb") as stream:
                reply = b""
                for command, count in commands:
                    client.sendall(command)
                    reply += b"".join(stream.readline() for _ in range(count))
                replies.append(reply)
    if not replies[0].endswith(b"low\r\nDELETED\r\n"):
        raise ValueError(replies[0])
    report["cases"]["jobs"] = dict(match=replies[0]==replies[1],reference=repr(replies[0]),
        candidate=repr(replies[1]),binary=sha256_file(ref))
    write_json_atomic(out/"comparison.json", report)
    print(out, {k:v["match"] for k,v in report["cases"].items()})
    return int(any(not v["match"] for v in report["cases"].values()))


if __name__ == "__main__":
    sys.exit(main())
