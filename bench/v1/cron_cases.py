"""Original expressions, zero times, NextN, invalid intervals and strict parsing."""
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

from baseline import HERE, build, sha256_file
from candidate import REV, candidate as candidate_compiler
from check import execute, write_json_atomic


def run(out, phase, exe):
    log = out / f"{phase}.jsonl"
    with log.open("wb") as f:
        proc = subprocess.run(["go","test","-json","-count=1","./cronexpr"],
                              env=dict(os.environ,TZ="UTC",KOVEN_CRON=str(exe)),cwd=out,stdout=f,stderr=subprocess.STDOUT)
    tests = {}
    for line in log.read_text().splitlines():
        if line.startswith("{"):
            x = json.loads(line)
            if x.get("Test") and x["Action"] in ("pass","fail","skip"):
                tests[x["Test"]] = x["Action"]
    print(phase,tests)
    if not tests:
        raise ValueError(log)
    return dict(code=proc.returncode,tests=tests,log=sha256_file(log))


def flags():
    for spec in ("@hourly","@daily","@weekly","@monthly","@yearly","@annually","15 3 * * 5L",
                 "30 3 15W 3/3 *","0 0 0 * Feb-Nov/2 thu#3 2000-2050",
                 "30 0 0 1-31/5 Oct-Dec * 2000,2006,2008,2013-2015","0 0 13 * 5",
                 "0 0 L,15W * ?","15,25 12 1W * *","15 12 * * 5#5","0 0 29 2 *",
                 "0 0 29 2 * 2024","0 0 31 2 *","*/17 0-59/5 3 * january,Dec MON-FRI *"):
        for start in ("2012-12-31T23:59:59Z","2024-02-28T23:59:59+08:00","2099-12-31T23:59:59Z"):
            yield ["-t",start,"-l","2006-01-02T15:04:05Z07:00","-n","8",spec]
    for when in ("20","2013","2023-03","2024-02-29","2024-01-01T22","2024-05-18T05:07","2024-01-02T03:04:05"):
        yield ["-t",when,"-n","3","0 15 * * Mon,Sat"]
    for spec in (" @daily ","0 0 * * 01","0 0 * * 07","0 0 * * 00"):
        yield ["-t","2024-01-01",spec]
    for spec in ("*/60 * * * * *","2-20/61 * * * * *","45 4 * * 6-7","* * *","* * * * * * * extra"):
        yield ["-t","2000",spec]


def main():
    work = Path(sys.argv[1]).resolve()
    out = Path(tempfile.mkdtemp(dir=work,prefix="cron-suite-"))
    print(out,flush=True)
    ref = work/"upstream/bin/cronexpr"
    src = work/"upstream/supercronic/cronexpr"
    fixture = HERE/"fixtures/cronexpr/bridge_test.go"
    exe,compiler = out/"cron",candidate_compiler(work)
    report = dict(revision=REV,compiler=sha256_file(compiler),binary_source=build(compiler,"cron",exe),
        binary=sha256_file(exe),driver=sha256_file(Path(__file__)),bridge=sha256_file(fixture),
        reference=sha256_file(ref),inputs={p.name:sha256_file(p) for p in src.glob("*.go")},cases=[])
    (out/"go.mod").write_text("module github.com/aptible/supercronic\n\ngo 1.22\n")
    root = out/"cronexpr"
    shutil.copytree(src,root)
    report["upstream"] = run(out,"original",exe)
    for path in root.glob("*_test.go"):
        source = path.read_text()
        # Keep the Go example name, format conversions and assertions unchanged.
        body, marker, tail = source.partition("func Benchmark")
        code = re.sub(r"(?<== )(ParseStrict|Parse|MustParse)\(",r"external\1(",body)+marker+tail
        path.write_text(code)
    shutil.copy(fixture,root)
    report["external"] = run(out,"external",exe)
    os.environ["TZ"] = "UTC"
    for args in flags():
        a,b = (execute([app,*args]) for app in (ref,exe))
        def normalized(x,app):
            return x[0], x[1], x[2].replace(str(app).encode(),b"cronexpr")
        same = normalized(a,ref) == normalized(b,exe)
        if not same:
            print(args,repr(a)[:155],repr(b)[:155])
        report["cases"].append(dict(argv=args,match=same,exits=[a[0],b[0]],
            outputs=[sha256(x[1]).hexdigest() for x in [a,b]],diagnostics=[x[2].decode() for x in [a,b]]))
    write_json_atomic(out/"comparison.json",report)
    rows = report["cases"]
    print(sum(x["match"] for x in rows),"/",len(rows))
    return int(any(x["code"] or len(x["tests"]) != 8 or set(x["tests"].values()) != {"pass"}
                   for x in [report["upstream"],report["external"]]) or any(not x["match"] for x in rows))


if __name__ == "__main__":
    sys.exit(main())
