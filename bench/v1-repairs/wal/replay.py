"""Replay original and updated WALs in both directions on 127.0.0.1."""
import argparse
from pathlib import Path
import os
import subprocess
import sys
import tempfile

from probe import sha, sources


def compare(work, original, candidate, root, legacy):
    from wal_replay import (REVISION, check_rejections, failed_reservation, queue_extra, recovery,
                            request, restore, stable, start, write_jobs)
    from failures import interrupt, allocation_retry, boundary

    cross = {}
    for name, writer, reader in [("original",original,candidate), ("koven",candidate,original)]:
        folder = root/name
        folder.mkdir()
        segments = write_jobs("koven",writer,folder)
        jobs = stable(restore("koven",reader,folder))
        # Each reader added a new job, kicked another and deleted a third.
        # Check the reader's resulting WAL with the original writer as well.
        with start("koven",writer,folder) as sock, sock.makefile("rb") as stream:
            request(sock, stream, b"peek 8", b"FOUND 8 1\r\nx")
            request(sock, stream, b"peek 5", b"NOT_FOUND")
            request(sock, stream, b"reserve-with-timeout 0", b"RESERVED 8 1\r\nx")
            request(sock, stream, b"reserve-with-timeout 0", b"RESERVED 2 0\r\n")
        if any(sha(folder/file) != digest for file,digest in segments.items()):
            raise ValueError("restart modified an existing segment")
        cross[name] = dict(segments=segments, jobs=jobs)
    if cross["original"]["jobs"] != cross["koven"]["jobs"]:
        raise ValueError("cross-version state mismatch")
    report = dict(cross=cross, rejected=check_rejections(root,candidate), boundary=boundary(root,candidate),
                  shortened_but_fits=interrupt(root,candidate,"delete","fits"),
                  reservation=failed_reservation(root,candidate), retry=allocation_retry(root,candidate),
                  interrupted={f"{fault}-{op}":interrupt(root,candidate,op,fault)
                               for fault in ("missing","short") for op in ("put","delete")})
    print("Koven cross-restarts, malformed logs, reservation, retry and interrupted writes OK",flush=True)
    if work:
        directory = root/"against-upstream"
        directory.mkdir()
        upstream = work/"upstream/beanstalkd"
        revision = subprocess.check_output(["git","-C",upstream,"rev-parse","HEAD"], text=True).strip()
        if revision != REVISION:
            raise ValueError("unexpected reference revision")
        results = recovery(directory,work,candidate,legacy)
        protocol = queue_extra(work/"upstream",directory,candidate)
        if not protocol["match"] or results["koven"]["jobs"]["koven"] != cross["koven"]["jobs"]:
            raise ValueError("inconsistent state or protocol")
        report["upstream"] = dict(revision=REVISION, writers=results, protocol=protocol)
        print("Six reader pairs (v5 and v7) OK" if legacy else "Four reader pairs (v7) OK")
    else:
        report["upstream"] = None
        print("No --work supplied, upstream and v5 checks skipped")
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("old-compiler","compiler","base","candidate","scripts","out"):
        parser.add_argument("--"+name, type=Path, required=True)
    parser.add_argument("--work", type=Path, help="pinned upstream and extended directories")
    parser.add_argument("--legacy", action="store_true", help="also check the 1.4.6 writer")
    args = parser.parse_args()
    if args.legacy and not args.work:
        parser.error("--legacy requires --work")
    sys.path[:0] = [str(args.base.resolve()), str(args.scripts.resolve())]
    from check import write_json_atomic
    args.out.mkdir(parents=True,exist_ok=True)
    root = Path(tempfile.mkdtemp(prefix="replay-",dir=args.out.resolve()))
    print(root,flush=True)
    os.environ["TMPDIR"] = str(root)
    binaries = []
    inputs = [("old",args.base,args.old_compiler), ("new",args.candidate,args.compiler)]
    def identity():
        return {name:dict(compiler=sha(compiler), source=sources(v1/"network"))
                for name,v1,compiler in inputs}
    before = identity()
    for name,v1,compiler in inputs:
        service = root/name
        subprocess.run([compiler.resolve(),"build","--project",v1.resolve()/"network/project.toml",
                        "--entry","server.run","-o",service], cwd=root, check=True, timeout=120)
        binaries.append(service)
    result = compare(args.work.resolve() if args.work else None, *binaries, root, args.legacy)
    from failures import sync_failures, tear
    reference = args.work.resolve()/"upstream/beanstalkd/beanstalkd" if args.work else None
    network = args.candidate.resolve()/"network"
    for fault in ("torn-bury", "torn-put", "publish"):
        result[fault] = tear(root, binaries[1], args.compiler.resolve(), network, reference, fault)
    result["sync_failures"] = sync_failures(root, binaries[1], args.compiler.resolve(), network)
    print("Server refused acknowledgement after four injected sync failures")
    if before != identity():
        raise ValueError("source or compiler changed")
    result.update(inputs=before, binaries={exe.name:sha(exe) for exe in binaries},
                  drivers={p.name:sha(p) for p in [Path(__file__), Path(__file__).with_name("failures.py"),
                      *(args.base/name for name in ("wal_replay.py","queue_persistence.py","queue_cases.py",
                                                    "services.py","network_checks.py"))]})
    write_json_atomic(root/"receipt.json", result)


if __name__ == "__main__":
    main()
