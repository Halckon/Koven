"""Read the same real binlog with both servers, then mutate the restored jobs."""
from hashlib import sha256
from pathlib import Path
import shutil
import sys
import tempfile

from baseline import HERE, build, sha256_file, sources
from candidate import REV, candidate as candidate_compiler
from check import write_json_atomic
from network_checks import packet
from queue_cases import REVISION, legacy_bin
from services import ephemeral, server


PAYLOADS = (b"\x00\xff\r\n", b"", b"removed", bytes(range(256))*10, b"later", b"kicked", b"again"*390)
STATES = ("buried","buried",None,"ready","delayed","ready","delayed")


def start(name, exe, folder):
    if name=="koven":
        return server([exe,"jobs","--serve","65535","--wal",folder,"4096"],folder)
    port = ephemeral()
    return server([exe,"-l","127.0.0.1","-p",str(port),"-b",folder,"-s","4096"],folder,port)


def request(sock, stream, cmd, expect=None):
    sock.sendall(cmd+b"\r\n")
    result = packet(stream)
    if expect is not None and result!=expect+b"\r\n":
        raise ValueError((cmd[:80],result[:80],expect[:80]))
    return result


def write_jobs(name, exe, folder):
    with start(name,exe,folder) as sock, sock.makefile("rb") as stream:
        for i,body in enumerate(PAYLOADS,1):
            if i==4:
                request(sock,stream,b"use second",b"USING second")
            delay = 3600 if i==5 else 0
            header = f"put {i} {delay} 60 {len(body)}\r\n".encode()
            request(sock,stream,header+body,f"INSERTED {i}".encode())
        def reserve(i):
            data = PAYLOADS[i-1]
            request(sock,stream,b"reserve",f"RESERVED {i} {len(data)}\r\n".encode()+data)
        reserve(1)
        reserve(2)
        request(sock,stream,b"bury 2 8",b"BURIED")
        # Reverse the creation order to discriminate the live FIFO from
        # upstream's first-full-record replay order after restart.
        request(sock,stream,b"bury 1 5",b"BURIED")
        request(sock,stream,b"use default",b"USING default")
        request(sock,stream,b"peek-buried",b"FOUND 2 0\r\n")
        request(sock,stream,b"use second",b"USING second")
        request(sock,stream,b"delete 3",b"DELETED")
        request(sock,stream,b"watch second",b"WATCHING 2")
        reserve(4)
        reserve(6)
        request(sock,stream,b"bury 6 9",b"BURIED")
        reserve(7)
        request(sock,stream,b"release 7 11 3600",b"RELEASED")
        request(sock,stream,b"kick 1",b"KICKED 1")
    segments = sorted(folder.glob("binlog.*"))
    if len(segments)<2:
        raise ValueError("missing segment rollover")
    return {f.name:sha256_file(f) for f in segments}


def restore(name, exe, folder):
    jobs = []
    with start(name,exe,folder) as sock, sock.makefile("rb") as stream:
        for i,(payload,state) in enumerate(zip(PAYLOADS,STATES),1):
            cmd = f"peek {i}".encode()
            if state is None:
                request(sock,stream,cmd,b"NOT_FOUND")
                continue
            request(sock,stream,cmd,f"FOUND {i} {len(payload)}\r\n".encode()+payload)
            result = request(sock,stream,f"stats-job {i}".encode())
            meta = dict(line.split(": ",1) for line in result.decode().splitlines() if ": " in line)
            if (meta["state"]!=state or int(meta["id"])!=i or int(meta["file"])<1
                    or not 0<=int(meta["age"])<=60 or
                    (state=="delayed" and not 3540<=int(meta["time-left"])<=3600)):
                raise ValueError((i,meta))
            jobs.append(meta)
        request(sock,stream,b"peek-buried",b"FOUND 1 4\r\n"+PAYLOADS[0])
        for cmd,expected in [(b"put 1 0 60 1\r\nx",b"INSERTED 8"),(b"kick-job 2",b"KICKED"),
                             (b"delete 5",b"DELETED"),(b"peek 5",b"NOT_FOUND")]:
            request(sock,stream,cmd,expected)
    return jobs


def stable(jobs):
    return [{k:v for k,v in meta.items() if k not in ("age","time-left")} for meta in jobs]


def main():
    work = Path(sys.argv[1]).resolve()
    out = Path(tempfile.mkdtemp(dir=work,prefix="queue-recovery-"))
    print(out,flush=True)
    compiler = candidate_compiler(work)
    service = out/"service"
    source = build(compiler,"service",service)
    engines = dict(reference=work/"upstream/beanstalkd/beanstalkd",koven=service)
    writers = engines.copy()
    if sys.argv[2:]==[]:
        writers["legacy"] = legacy_bin(work,out)
    elif sys.argv[2:]!=["--current"]:
        raise ValueError("expected --current or no option")
    report = dict(revision=REV,compiler=sha256_file(compiler),upstream=REVISION,source=source,
                  binaries={k:sha256_file(p) for k,p in writers.items()},
                  drivers={p:sha256_file(HERE/p) for p in ("queue_persistence.py","queue_cases.py",
                           "network_checks.py","services.py")},payloads=[sha256(d).hexdigest() for d in PAYLOADS],
                  cases={})
    for writer,app in writers.items():
        directory = out/writer
        directory.mkdir()
        hashes = write_jobs(writer,app,directory)
        case = dict(segments=hashes)
        for reader,exe in engines.items():
            dest = out/(writer+"-"+reader)
            dest.mkdir()
            for file,digest in hashes.items():
                if sha256_file(Path(shutil.copyfile(directory/file,dest/file)))!=digest:
                    raise ValueError("segment changed")
            case[reader] = restore(reader,exe,dest)
            # Read the mutations from disk with the other implementation.
            other = "reference" if reader=="koven" else "koven"
            with start(other,engines[other],dest) as sock, sock.makefile("rb") as stream:
                request(sock,stream,b"peek 8",b"FOUND 8 1\r\nx")
                request(sock,stream,b"peek 5",b"NOT_FOUND")
                request(sock,stream,b"reserve-with-timeout 0",b"RESERVED 8 1\r\nx")
                request(sock,stream,b"reserve-with-timeout 0",b"RESERVED 2 0\r\n")
            case[reader+"_second_restart"] = other
        case["match"] = stable(case["reference"])==stable(case["koven"])
        print(writer,len(hashes),case["match"],flush=True)
        report["cases"][writer] = case
    # Compare the Koven writer with the upstream writer as well. A
    # matching pair of readers can agree about incorrectly written state.
    def semantic(writer):
        jobs = stable(report["cases"][writer]["reference"])
        return [{k:v for k,v in m.items() if k!="file"} for m in jobs]
    if semantic("reference")!=semantic("koven"):
        raise ValueError("Koven log changed job semantics")
    if source!=sources("service") or report["binaries"]!={k:sha256_file(p) for k,p in writers.items()}:
        raise ValueError("changed input")
    report["same_writer_semantics"] = True
    write_json_atomic(out/"comparison.json",report)
    return int(not all(case["match"] for case in report["cases"].values()))


if __name__=="__main__":
    sys.exit(main())
