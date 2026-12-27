"""Check queue replay, malformed records and failed acknowledgements on loopback."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tempfile

from baseline import build, sha256_file, sources
from check import write_json_atomic
from network_checks import queue_extra
from queue_cases import REVISION, legacy_bin
from queue_persistence import request, restore, stable, start, write_jobs
from services import server


def recovery(root, work, service, legacy):
    readers = dict(reference=work/"upstream/beanstalkd/beanstalkd", koven=service)
    writers = readers.copy()
    if legacy:
        writers["legacy"] = legacy_bin(work, root)
    results = {}
    for name, writer in writers.items():
        src = root/name
        src.mkdir()
        hashes = write_jobs(name, writer, src)
        # A renamed current writer must not satisfy the v5 migration check.
        version = 5 if name == "legacy" else 7
        for file in hashes:
            with (src/file).open("rb") as segment:
                if segment.read(4) != version.to_bytes(4, "little"):
                    raise ValueError(("wrong segment version", name, file))
        jobs = {}
        for reader, exe in readers.items():
            folder = root/(name+"-"+reader)
            folder.mkdir()
            for file, digest in hashes.items():
                if sha256_file(Path(shutil.copyfile(src/file, folder/file))) != digest:
                    raise ValueError("segment changed")
            jobs[reader] = stable(restore(reader, exe, folder))
            other = "reference" if reader == "koven" else "koven"
            with start(other, readers[other], folder) as sock, sock.makefile("rb") as stream:
                request(sock, stream, b"peek 8", b"FOUND 8 1\r\nx")
                request(sock, stream, b"peek 5", b"NOT_FOUND")
                request(sock, stream, b"reserve-with-timeout 0", b"RESERVED 8 1\r\nx")
                request(sock, stream, b"reserve-with-timeout 0", b"RESERVED 2 0\r\n")
        if jobs["koven"] != jobs["reference"]:
            raise ValueError((name, jobs))
        results[name] = dict(version=version, segments=hashes, jobs=jobs, writer=sha256_file(writer))
    def semantics(writer):
        return [{k:v for k,v in row.items() if k != "file"}
                for row in results[writer]["jobs"]["reference"]]
    for writer in writers:
        if semantics(writer) != semantics("reference"):
            raise ValueError(("writer mismatch", writer))
    return results


def check_rejections(root, service):
    # Only edit copies of an actual current-format segment. Closing a corrupt
    # log must neither allocate a successor nor alter the damaged input.
    data = (root/"koven/binlog.1").read_bytes()
    header = 8 + int.from_bytes(data[4:8], "little")
    size = int.from_bytes(data[header+32:header+36], "little")
    end = header + 80 + size
    if size != 6 or data[end-2:end] != b"\r\n":
        raise ValueError("unexpected first payload")
    cases = {
        "empty": (b"", "empty segment"),
        "version": (b"\x99"+data[1:], "unknown log version"),
        "header": (data[:3], "incomplete record"),
        "name": (data[:8], "short record"),
        "missing": (data[:4+84], "missing record"),
        "body": (data[:end-1], "invalid job body"),
        "terminator": (data[:end-1]+b"x"+data[end:], "invalid job body"),
        "state": (data[:header+76]+b"\x05"+data[header+77:], "invalid job state"),
    }
    for name, (raw, message) in cases.items():
        folder = root/("broken-"+name)
        folder.mkdir()
        log = folder/"binlog.1"
        log.write_bytes(raw)
        run = subprocess.run([service, "jobs", "--serve", "65535", "--wal", folder, "4096"],
                             cwd=folder, capture_output=True, timeout=5)
        if (run.returncode != 1 or run.stderr != f"queue log: {message}\n".encode()
                or log.read_bytes() != raw or list(folder.iterdir()) != [log]):
            raise ValueError((name, run.returncode, run.stderr))
    return {key: msg for key, (_, msg) in cases.items()}


def failed_reservation(root, service):
    # Force the second segment reservation to fail. The first acknowledged
    # job must survive and the failed job must not be visible after restart.
    folder = root / "allocation"
    folder.mkdir()
    args = [service, "jobs", "--serve", "65535", "--wal", folder, "256"]
    with server([*args, "10"], folder) as sock, sock.makefile("rb") as stream:
        request(sock, stream, b"put 1 0 60 1\r\na", b"INSERTED 1")
        previous = sha256_file(folder / "binlog.1")
        request(sock, stream, b"put 2 0 60 1\r\nb", b"OUT_OF_MEMORY")
        request(sock, stream, b"peek 2", b"NOT_FOUND")
    if sha256_file(folder / "binlog.1") != previous:
        raise ValueError("failed reservation changed a committed job")
    with server(args, folder) as sock, sock.makefile("rb") as stream:
        request(sock, stream, b"peek 1", b"FOUND 1 1\r\na")
        request(sock, stream, b"peek 2", b"NOT_FOUND")
    return previous


def main(work, compiler, legacy):
    root = Path(tempfile.mkdtemp(dir=work, prefix="queue-candidate-"))
    print(root, flush=True)
    service = root/"service"
    identity = sha256_file(compiler)
    source = build(compiler, "service", service)
    upstream = work/"upstream/beanstalkd"
    if subprocess.check_output(["git", "-C", upstream, "rev-parse", "HEAD"], text=True).strip() != REVISION:
        raise ValueError("unexpected reference revision")
    results = recovery(root, work, service, legacy)
    rejected = check_rejections(root, service)
    preserved = failed_reservation(root, service)
    extra = queue_extra(work/"upstream", root, service)
    if not extra["match"] or identity != sha256_file(compiler) or source != sources("service"):
        raise ValueError("protocol mismatch or input changed")
    write_json_atomic(root/"comparison.json", dict(compiler=identity, source=source, writers=results,
                      upstream=REVISION, rejected=rejected, allocation=preserved, protocol=extra))
    print("reader pairs", 2*len(results), "malformed logs", len(rejected), "reservation and protocol OK")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("work", type=Path)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("--legacy", action="store_true")
    args = parser.parse_args()
    main(args.work.resolve(), args.compiler.resolve(), args.legacy)
