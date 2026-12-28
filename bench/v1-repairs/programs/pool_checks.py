"""Compare complete TCP replies with the unmodified Rust Book chapter 21 final server."""
from contextlib import ExitStack
from hashlib import sha256
import json
from pathlib import Path
import select
import socket
import subprocess
import sys
import time

BOOK = "0dc9b6b273e51160f839868c1b8287a4e4221cec"


def request(client, path):
    client.sendall(b"GET "+path+b" HTTP/1.1\r\nHost: localhost\r\n\r\n")


def read(client):
    with client.makefile("rb") as stream:
        return stream.read()


def exercise(folder, exe, mode, upstream):
    count = 9 if mode == "reuse" else 2
    args = [exe, "reuse"] if count == 9 else [exe]
    process = subprocess.Popen(args, cwd=folder, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    logs = b""

    def line():
        if not select.select([process.stdout], [], [], 5)[0]:
            raise TimeoutError((mode, "missing server event"))
        return process.stdout.readline()

    def connect():
        for _ in range(100):
            if process.poll() is not None:
                raise RuntimeError((mode, "server exited early", process.returncode))
            try:
                return connections.enter_context(socket.create_connection(("127.0.0.1", port), timeout=12))
            except ConnectionRefusedError:
                time.sleep(.02)
        raise TimeoutError((mode, "not listening"))

    try:
        port = 7878 if upstream else int(line())
        with ExitStack() as connections:
            if mode in ("slow", "partial"):
                first = connect()
                if mode == "slow":
                    request(first, b"/sleep")
                    logs = line()
                    if b"got a job" not in logs:
                        raise ValueError(logs)
                else:
                    first.sendall(b"GET / HT")
                second = connect()
                request(second, b"/missing")
                replies = [read(second)]
                if select.select([first], [], [], 0)[0]:
                    raise ValueError((mode, "second request did not finish first"))
                if mode == "partial":
                    first.sendall(b"TP/1.1\r\nHost: localhost\r\n\r\n")
                replies.append(read(first))
            else:
                replies = []
                for i in range(count):
                    if mode == "idle" and i:
                        # Wait past the listener's 10-second accept timeout.
                        time.sleep(11)
                    client = connect()
                    if mode == "eof":
                        client.sendall(b"GET / HTTP/1.1" if i == 0 else b"GET /missing HTTP/1.1")
                        client.shutdown(socket.SHUT_WR)
                    else:
                        request(client, b"/" if i % 2 == 0 else b"/missing")
                    replies.append(read(client))
            process.wait(timeout=5)
    finally:
        if process.poll() is None:
            process.kill()
        extra, err = process.communicate()
    events = (logs+extra).decode().splitlines()
    if process.returncode or err or events.count("Shutting down.") != 1 or not all(replies):
        raise ValueError((mode, process.returncode, err, events))
    jobs = 0
    for i in range(4):
        n = events.count(f"Worker {i} got a job; executing.")
        jobs += n
        if (events.count(f"Worker {i} disconnected; shutting down.") != 1 or
                events.count(f"Shutting down worker {i}") != 1 or (count == 9 and n < 2)):
            raise ValueError((mode, i, events))
    if jobs != count:
        raise ValueError((mode, jobs))
    return replies


def check(book, reference, candidate, output):
    if subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=book, text=True).strip() != BOOK:
        raise ValueError("unexpected Rust Book version")
    folder = book/"listings/ch21-web-server/no-listing-07-final-code"
    inputs = {}
    for name in ("hello.html", "404.html", "src/lib.rs", "src/main.rs"):
        source = folder/name
        content = source.read_bytes()
        if content != subprocess.check_output(["git", "show", BOOK+":"+source.relative_to(book).as_posix()], cwd=book):
            raise ValueError(("modified Rust Book file", name))
        inputs[name] = sha256(content).hexdigest()
    binaries = dict(reference=sha256(reference.read_bytes()).hexdigest(),
                    candidate=sha256(candidate.read_bytes()).hexdigest())
    results = {}
    for mode in ("serial", "partial", "slow", "idle", "eof", "reuse"):
        # The unmodified program exits after two requests. Nine is a Koven-only lifecycle test.
        expected = [serial[i % 2] for i in range(9)] if mode == "reuse" else exercise(folder, reference, mode, True)
        if mode == "serial":
            serial = expected
        actual = exercise(folder, candidate, mode, False)
        if actual != expected:
            raise ValueError((mode, "reply bytes differ"))
        results[mode] = [sha256(row).hexdigest() for row in actual]
        print(mode, len(actual), "replies", flush=True)
    report = dict(book=BOOK, inputs=inputs, binaries=binaries, cases=results,
                  driver=sha256(Path(__file__).read_bytes()).hexdigest())
    output.write_text(json.dumps(report, indent=2)+"\n")


if __name__ == "__main__":
    check(*(Path(arg).resolve() for arg in sys.argv[1:]))
