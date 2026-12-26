#!/usr/bin/env python3
"""Test-only I/O adapters for V1. No parsing of the input or expected results.

Invoke as host_io.py BUILT_PROGRAM [ARGS...]. Only forward bytes written
by the program. Never open /dev/stdout for writing (it may truncate a file).
"""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def main(app, args):
    if Path(app).name == "xsv" and args:
        if args[0] in ("partition","split"):
            # Koven computes every output path, including collision resolution.
            action,*rest = args
            probe = subprocess.run([app,action,"--host-input",*rest],stdout=subprocess.PIPE)
            if probe.returncode:
                return probe.returncode
            if probe.stdout not in (b"stdin\n",b"file\n"):
                raise ValueError("unknown input mode")
            # The path plan and the real partition must receive identical
            # bytes, including for piped stdin that cannot be rewound.
            data = sys.stdin.buffer.read(67108865) if probe.stdout==b"stdin\n" else None
            listing = subprocess.run([app,action,"--paths",*rest],input=data,stdout=subprocess.PIPE)
            if listing.returncode:
                return listing.returncode
            for raw in listing.stdout.splitlines():
                parent = Path(os.fsdecode(raw)).parent.resolve()
                if not parent.is_relative_to(Path.cwd().resolve()):
                    raise ValueError("partition adapter only creates test directories below cwd")
                parent.mkdir(parents=True,exist_ok=True)
            return subprocess.run([app,*args],input=data).returncode
        if args[0] == "count":
            for arg in args[1:]:
                path, index = Path(arg), Path(arg + ".idx")
                if index.is_file() and path.is_file():
                    args += ["--data-time", str(path.stat().st_mtime_ns),
                             "--index-time", str(index.stat().st_mtime_ns)]
                    break
        os.execv(app, [app, *args])
    if Path(app).name == "fft":
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp) / "result"
            result = subprocess.run([app, *args, "-", output])
            if result.returncode:
                return result.returncode
            with output.open("rb") as stream:
                shutil.copyfileobj(stream, sys.stdout.buffer)
        return 0
    files = Path(app).name in ("cat","sort","tsort")
    awk = Path(app).name == "goawk"
    stream = Path(app).name in ("minigzip-stream","pigz-stream")
    if files or awk or stream or (Path(app).name == "bbolt" and
            (args[:1]==["buckets"] or ("--format" in args and args[args.index("--format")+1:][:1] == ["bytes"]))):
        with tempfile.TemporaryDirectory() as temp:
            output = Path(temp)/"bytes"
            cmd = [app,"--bytes-to",output,*args] if files or awk or stream else [app,*args,"--bytes-to",output]
            result = subprocess.run(cmd,stdout=subprocess.PIPE)
            if result.stdout:
                raise ValueError("byte adapter requires exclusive file output")
            if output.is_file():
                # cat can write later inputs after a failure; tsort prints
                # the partial order even when reporting a cycle.
                with output.open("rb") as source:
                    shutil.copyfileobj(source,sys.stdout.buffer)
            elif Path(app).name != "sort" and not result.returncode:
                raise ValueError("missing byte output")
        return result.returncode
    if "--raw" not in args:
        os.execv(app, [app, *args])
    with tempfile.TemporaryDirectory() as temp:
        output = Path(temp) / "result"
        i = args.index("--raw")
        result = subprocess.run([app, *args[:i], "--raw-to", output, *args[i+1:]])
        if result.returncode:
            return result.returncode
        with output.open("rb") as stream:
            shutil.copyfileobj(stream, sys.stdout.buffer)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1], sys.argv[2:]))
