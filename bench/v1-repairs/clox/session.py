"""Verify successive prompts before sending more input, with the terminal still open."""
import json
import os
from pathlib import Path
import pty
import select
import subprocess
import sys
import termios


def expect(fd, want):
    result = b""
    while len(result) < len(want):
        if not select.select([fd], [], [], 5)[0]:
            raise ValueError(("missing live prompt", result, want))
        chunk = os.read(fd, 4096)
        if not chunk:
            raise ValueError(("unexpected EOF", result, want))
        result += chunk
    if result != want:
        raise ValueError((result, want))
    return result


def session(exe):
    # Keep canonical input and Ctrl-D, but suppress echo and CR rewriting.
    master, slave = pty.openpty()
    try:
        mode = termios.tcgetattr(slave)
        mode[3] &= ~termios.ECHO
        mode[1] &= ~termios.OPOST
        termios.tcsetattr(slave, termios.TCSANOW, mode)
        with subprocess.Popen([exe], stdin=slave, stdout=slave, stderr=subprocess.PIPE) as process:
            try:
                out = expect(master, b"> ")
                for data, want in (
                    (b"var n=1;\n", b"> "),
                    (b"print n;\n", b"1\n> "),
                    (b"print bad;\n", b"> "),
                    (b"n=n+1;print n;\n", b"2\n> "),
                    (b"\x04", b"\n"),
                ):
                    if os.write(master, data) != len(data):
                        raise ValueError("short PTY write")
                    out += expect(master, want)
                status = process.wait(timeout=5)
                error = process.stderr.read()
                if status or error != b"Undefined variable 'bad'.\n[line 1] in script\n":
                    raise ValueError((status, error))
                if select.select([master], [], [], 0)[0]:
                    raise ValueError("extra PTY output")
                return [out.decode(), error.decode()]
            finally:
                if process.poll() is None:
                    process.kill()
    finally:
        os.close(master)
        os.close(slave)


def check(reference, candidate, line, output):
    terminal = session(reference)
    if terminal != session(candidate):
        raise ValueError("interactive transcript differs")
    # The public readLine contract cannot reconstruct fgets's final line number.
    endings = {}
    for name, tail in (("eof", b""), ("lf", b"\n"), ("crlf", b"\r\n")):
        data = b"print 2"+tail
        sample = subprocess.run([line], input=data, capture_output=True, check=True, timeout=5)
        if sample.stdout != b"7 bytes: print 2\nEOF\n" or sample.stderr:
            raise ValueError(("unexpected readLine result", name, sample))
        oracle = subprocess.run([reference], input=data, capture_output=True, check=True, timeout=5)
        number = 2 if tail else 1
        want = f"[line {number}] Error at end: Expect ';' after value.\n".encode()
        if oracle.stderr != want or oracle.stdout != b"> > \n":
            raise ValueError(("unexpected clox result", name, oracle))
        endings[name] = [sample.stdout.decode(), oracle.stderr.decode()]
    output.write_text(json.dumps(dict(terminal=terminal, endings=endings), indent=2)+"\n")
    print("live PTY and three readLine boundaries verified")


if __name__ == "__main__":
    check(*(Path(arg).resolve() for arg in sys.argv[1:]))
