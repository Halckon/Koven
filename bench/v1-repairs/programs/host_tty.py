#!/usr/bin/env python3
"""Only raw TTY setup, window size, input transport and 1 ms timer pulses.

The Koven process owns key decoding, timer state, ANSI rendering and file I/O.
Use a private terminal or PTY and an explicit executable and mode.
"""
import os
from contextlib import ExitStack
import select
import signal
import subprocess
import sys
import termios
import tty


def write_all(stream, data):
    """Window signals can interrupt a blocking write partway through a frame."""
    view = memoryview(data)
    while view:
        n = stream.write(view)
        if not n:
            raise BrokenPipeError
        view = view[n:]


def bracketed_paste(enabled):
    write_all(sys.stdout.buffer, b"\x1b[?2004h" if enabled else b"\x1b[?2004l")
    sys.stdout.buffer.flush()


def main(argv):
    if len(argv) < 2 or argv[1] not in ("kilo","timer-live"):
        raise SystemExit("expected EXECUTABLE (kilo FILENAME | timer-live)")
    old = termios.tcgetattr(0)
    timer = argv[1] == "timer-live"
    resized = True

    def resize(signum, frame):
        nonlocal resized
        resized = True

    previous = signal.signal(signal.SIGWINCH,resize)
    try:
        tty.setraw(0)
        # Wake immediately on child exit even if no further keys arrive.
        with ExitStack() as handles:
            if timer and os.isatty(1):
                handles.callback(bracketed_paste, False)
                bracketed_paste(True)
            read_fd,write_fd = os.pipe()
            done = handles.enter_context(os.fdopen(read_fd,"rb",buffering=0))
            with os.fdopen(write_fd,"wb",buffering=0):
                app = handles.enter_context(subprocess.Popen(argv,stdin=subprocess.PIPE,
                    pass_fds=(write_fd,),bufsize=0))
            try:
                while app.poll() is None:
                    if resized and not timer:
                        resized = False
                        rows,cols = termios.tcgetwinsize(0)
                        write_all(app.stdin, f"W {rows} {cols}\n".encode())
                    ready,_,_ = select.select([0,done],[],[],.001 if timer else .1)
                    if done in ready:
                        break
                    if 0 in ready:
                        data = os.read(0,4096)
                        if not data:
                            break
                        write_all(app.stdin, b"K "+data.hex().encode()+b"\n")
                    else:
                        write_all(app.stdin, b"T\n")
            except BrokenPipeError:
                pass
            finally:
                app.stdin.close()
            return app.wait(timeout=5)
    finally:
        # Test PTYs are private. Flush unread test keys like Kilo does so
        # Darwin does not leave the PENDIN flag set on the restored slave.
        termios.tcsetattr(0,termios.TCSAFLUSH,old)
        signal.signal(signal.SIGWINCH,previous)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
