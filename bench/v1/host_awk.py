#!/usr/bin/env python3
"""Run GoAWK pipe fixtures in a private directory with closed command selection.

No AWK expression, shell variable, file name or input is interpolated into a
command. Only the fixed commands below can be requested by the test process.
A separate stdout stream prevents program output from becoming control input.
"""
from pathlib import Path
import os
import stat
import select
import subprocess
import sys
import tempfile


# Selected literally from the pinned upstream pipe tests. Execute the real
# POSIX utilities with their own stdin, stdout and status, never a golden.
COMMANDS = (
    "sort", "cat", "true", "yes | true", "cat ; exit 3", "echo boo ; exit 5",
    "read x ; echo $x ; exit 12", "echo xxx | (cat ; exit 4)", "echo x | tr -d '\\12'",
    "echo 1 > f",
)


def relay(directory, work, operation):
    request = (directory/"command").read_text()
    payload = (directory/"payload").read_bytes()
    if operation==b"WRITE\n":
        if request!="/dev/full" or not sys.platform.startswith("linux"):
            raise ValueError("only the Linux full-device fixture may be written")
        fd = os.open(request,os.O_WRONLY | os.O_NOFOLLOW)
        try:
            mode = os.fstat(fd)
            if not stat.S_ISCHR(mode.st_mode) or mode.st_rdev!=os.makedev(1,7):
                raise ValueError("unexpected device")
            try:
                n = os.write(fd,payload)
            except OSError as exc:
                return -1,os.strerror(exc.errno).lower().encode()
            if n!=len(payload):
                raise ValueError("short device write")
            return 0,b""
        finally:
            os.close(fd)
    if request == "rm -f f":
        # This is the file made by the preceding test command. Work is
        # fresh for each run, not the user's cwd.
        (work/"f").unlink(missing_ok=True)
        return 0,b""
    command = next((literal for literal in COMMANDS if literal == request),None)
    if command is None:
        raise ValueError("command not declared by the pipe fixtures")
    child = subprocess.run(["/bin/sh","-c",command],input=payload,stdout=subprocess.PIPE,cwd=work,
                           env=dict(PATH="/usr/bin:/bin",LC_ALL="C",HOME=str(work)),timeout=3)
    return child.returncode,child.stdout


def main(app, args):
    if "--relay-dir" in args or "--bytes-to" in args:
        raise ValueError("relay owns both transport paths")
    if "-f" in args:
        i = args.index("-f")+1
        args[i] = str(Path(args[i]).resolve())
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        work = directory/"work"
        work.mkdir()
        output = directory/"stdout"
        (directory/"input").write_bytes(sys.stdin.buffer.read())
        command = [app,"--relay-dir",directory,"--bytes-to",output,*args]
        with subprocess.Popen(command,stdin=subprocess.PIPE,stdout=subprocess.PIPE,cwd=work,
                              bufsize=0) as process:
            try:
                while True:
                    if not select.select([process.stdout],[],[],5)[0]:
                        raise TimeoutError("unresponsive pipe fixture")
                    message = process.stdout.readline(32)
                    if message == b"":
                        break
                    if message not in (b"RUN\n",b"WRITE\n"):
                        raise ValueError("unexpected bytes on control channel")
                    code,data = relay(directory,work,message)
                    (directory/"result").write_bytes(data)
                    process.stdin.write(f"{code}\n".encode())
                status = process.wait(timeout=3)
            finally:
                if process.poll() is None:
                    process.kill()
                    process.wait()
        if status == 0:
            sys.stdout.buffer.write(output.read_bytes())
        return status


if __name__ == "__main__":
    sys.exit(main(str(Path(sys.argv[1]).resolve()),sys.argv[2:]))
