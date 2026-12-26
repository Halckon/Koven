"""Replay the same source, fixtures and process outputs on a second host.

The macOS receipt is an equivalence oracle for portability, not upstream
conformance. The native ARM Linux run records the backend refusal separately.
"""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile

from baseline import HERE, ROOT, REV, build_args, sources, verified
from check import canonical, sha256_file, write_json_atomic
import cli_matrix
from cron_cases import flags as cron_flags
from terminal_cases import traces
from projects import log_record
from services import server, http_result

TARGETS = {
    "sort": "sort", "wc": "wc", "countwords": "countwords", "mapreduce": "mapreduce",
    "cat": "cat", "tsort": "tsort", "minigrep": "minigrep", "xsv": "xsv", "b2sum": "b2sum",
    "minigzip": "minigzip", "jq": "jq", "lox": "lox", "goawk": "goawk", "rg": "rg",
    "bbolt": "bbolt", "leveldb": "leveldb", "rust-book": "service", "mongoose": "service",
    "beanstalkd": "service", "kilo": "events", "bubbletea": "events", "pigz": "minigzip",
    "pngtest": "png", "b3sum": "b3sum", "fft": "fft", "matmul": "matmul", "ledger": "ledger",
    "cronexpr": "cron",
}
HOSTS = {"mac": ("Darwin","arm64"), "arm-check": ("Linux","aarch64"),
         "translated": ("Linux","x86_64"), "native-linux": ("Linux","x86_64")}


def pack(work, destination, seed=None):
    destination.mkdir(parents=True)
    for name in sorted(set(TARGETS.values())):
        for src in sources(name):
            target = destination / "bench/v1" / src
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(HERE/src, target)
    for script in ("baseline", "portable", "services", "projects", "check", "cli_matrix", "cron_cases", "terminal_cases"):
        shutil.copyfile(HERE/(script+".py"),destination/"bench/v1"/(script+".py"))
    shutil.copytree(ROOT/"conformance",destination/"conformance")
    (destination / "scripts").mkdir()
    for script in ("bench_run","bench_compare","conformance_evidence","conformance_runner","e2_two_source_shadow_pilot",
                   "conformance_expectations","conformance_registry","conformance_catalogs",
                   "conformance_v047_probes","conformance_probe_oracles","conformance_diagnostics"):
        shutil.copyfile(ROOT/"scripts"/(script+".py"), destination/"scripts"/(script+".py"))
    up = work / "upstream"
    data = destination / "fixtures"
    data.mkdir()
    (data/"test.txt").write_bytes(b"short text\nalpha beta\nlast")
    (data/"blob").write_bytes(bytes(range(256))*1024 + b"last")
    (data/"a.csv").write_bytes(b'x,y\n1,"two\nthree"\n4,b\n')
    (data/"000001.log").write_bytes(log_record(7,b"\x01\x01a\x03one\x00\x01b",2))
    if seed is not None:
        # Only generated binary fixtures cross hosts. The remaining inputs
        # have a stable byte representation independent of local zlib.
        for name in ("a.gz","tiny.db","test.png","000002.ldb","000003.ldb"):
            shutil.copyfile(seed/name,data/name)
        (data/"hello.html").write_bytes(b"<!doctype html>\n<title>Snapshot</title>\n")
        (data/"404.html").write_bytes(b"<!doctype html>\n<title>Missing</title>\n")
        (data/"add.lox").write_bytes(b'print "rows " + "joined"; print 7 + 6 * 5;\n')
        (data/"closure.lox").write_bytes(
            b'fun next(n) { fun step() { n = n + 1; return n; } return step; }\n'
            b'var inc = next(41); print inc(); print inc();\n')
        (data/"journal").write_bytes(
            b"2024-01-31 * Grocery\n    Expenses:Food  17.50 USD\n    Assets:Cash\n\n"
            b"2024-02-29 * Refund\n    Assets:Cash  3.25 USD\n    Expenses:Food\n")
        print(destination)
        return
    (data/"a.gz").write_bytes(gzip.compress((data/"blob").read_bytes(),mtime=0))
    root = up/"rust-book/listings/ch21-web-server/listing-21-09"
    for file in ("hello.html","404.html"):
        shutil.copyfile(root/file,data/file)
    for src,dst in [("libpng/pngtest.png","test.png"),("craftinginterpreters/test/operator/add.lox","add.lox"),
                    ("craftinginterpreters/test/closure/assign_to_closure.lox","closure.lox")]:
        shutil.copyfile(up/src,data/dst)
    (data/"journal").write_text((up/"ledger/test/baseline/cmd-accounts.test").read_text().split("\ntest accounts\n")[0])
    subprocess.run([up/"bin/bbolt","bench","--count","8","--work","--page-size","4096",
                    "--path",data/"tiny.db"],capture_output=True,check=True,timeout=20)
    print(destination)


def cases():
    yield "sort", ["-t",":","-k","2,2n"], b"a:10\r\nz:2\r\nx:9", []
    yield "tsort", [], b"a b a c c d b d", []
    yield "cat", ["test.txt","-"], b"\0x\r\nend", []
    yield "cat", ["--bytes-to","raw","blob"], b"", ["raw"]
    yield "wc", ["-clwmL"], b"xy\r\nx\0y\xff", []
    yield "wc", ["--utf8","-m"], "中ßΣ".encode(), []
    yield "countwords", [], "Été été ÉTÉ Koven KOVEN 中文".encode(), []
    yield "mapreduce", [], b"", []
    yield "minigrep", ["BETA","test.txt","--ignore-case"], b"", []
    yield "rg", ["-n","^a.+a","test.txt"], b"", []
    yield "xsv", ["count","a.csv"], b"", []
    yield "xsv", ["select","y,x","a.csv"], b"", []
    yield "xsv", ["stats","--everything","a.csv"], b"", []
    yield "xsv", ["index","a.csv"], b"", ["a.csv.idx"]
    yield "b2sum", ["-a","blake2sp","--tag","-"], b"abc", []
    yield "b3sum", ["--no-names","--length","131","blob"], b"", []
    yield "minigzip", ["blob","--bytes-to","test.gz"], b"", ["test.gz"]
    yield "minigzip", ["-d","a.gz","--bytes-to","plain"], b"", ["plain"]
    yield "pigz", ["--parallel","blob","--bytes-to","parallel.gz"], b"", ["parallel.gz"]
    yield "jq", ["-c",".meta.kind"], b'{"meta":{"kind":1}}\n', []
    yield "lox", ["add.lox"], b"", []
    yield "lox", ["closure.lox"], b"", []
    yield "goawk", ["{print $2}"], b"first second\n", []
    yield "bbolt", ["info","tiny.db"], b"", []
    yield "leveldb", ["dump","000001.log"], b"", []
    yield "kilo", ["edit","edit.txt"], b"a b c backspace d save\n", ["edit.txt"]
    yield "bubbletea", ["timer"], b"tick s tick r tick s tick q tick\n", []
    yield "fft", ["1","2","3","4"], b"", []
    yield "matmul", ["16"], b"", []
    yield "pngtest", ["test.png","out.png","samples"], b"", ["out.png","samples"]
    yield "ledger", ["accounts","journal"], b"", []
    yield "cronexpr", ["*/5","2016-02-28T23:59:59Z"], b"", []


def extra_cases():
    for name in ("--channel","--after-join"):
        yield "mapreduce",[name],b"",[]
    for flags in (["-c","[inputs|.+1]"],["-nc","first(inputs)"],["-c","[sin,cos,modf]"]):
        yield "jq",flags,b"1\n2\n-0.0\n",[]
    yield "jq",["-nc","[fma((1,2);(3,4);(5,6))]"],b"",[]
    yield "jq",["-nc","reduce range(10) as $i (0;.+$i)"],b"",[]
    yield "goawk",['BEGIN{FS=":"} {v[$1]+=$2} END{print v["x"],v["y"]}'],b"x:2\ny:3\nx:4\n",[]
    yield "goawk",['/^[[:alpha:]]+[0-9]+$/ {print NR,$0}'],b"foo2\n.1\nAB3\n",[]
    for args in (["stats","-j","2","--everything"],["sort","-s","x","-N"],["frequency","-s","x"],["sort","-R"]):
        yield "xsv",[*args,"a.csv"],b"",[]
    for prog in ("b2sum","b3sum"):
        for n in (0,127,128,129,1023,1024,1025,2049):
            data = bytes(x%251 for x in range(n))
            yield prog,["-a","blake2bp","-"] if prog=="b2sum" else ["--no-names","--length","99","-"],data,[]
    for args in (["check","tiny.db"],["inspect","tiny.db"],["keys","tiny.db","data","--format","redacted"],
                 ["surgery","meta","validate","tiny.db"],["get","tiny.db","data","inner",'k"v',"键"]):
        yield "bbolt",args,b"",[]
    yield "bbolt",["compact","-o","small.db","tiny.db"],b"",["small.db"]
    yield "bbolt",["check","small.db"],b"",[]
    yield "bbolt",["surgery","revert-meta-page","tiny.db","--output","prev.db"],b"",["prev.db"]
    yield "bbolt",["check","prev.db"],b"",[]
    for file in ("000002.ldb","000003.ldb"):
        yield "leveldb",["dump",file],b"",[]
    for args in (["bal","--flat"],["reg"],["print"],["stats"]):
        yield "ledger",["--args-only","--now=2024/06/15","-f","journal",*args],b"",[]
    for n in (2,4,8,32,64,96):
        yield "matmul",[str(n)],b"",[]
    for n in (3,4,5,7,8,16,32,64):
        yield "fft",[str(i%11-2) for i in range(n)],b"",[]
    for args in (["-w","alpha"],["-n","-e","a.*a"],["-F","beta"]):
        yield "rg",[*args,"test.txt"],b"",[]
    for words in traces():
        yield "bubbletea",["timer-trace"],(words+"\n").encode(),[]


def effects(out,root):
    for name,data in cli_matrix.fixtures().items():
        (root/name).write_bytes(data)
    # Include failures and invalid UTF-8. Compare the exact process effect,
    # while keeping the exit status visible in the receipt.
    items = list(cli_matrix.cases()) + [("cronexpr",args,b"") for args in cron_flags()]
    for i,(name,flags,raw) in enumerate(items):
        observed = cli_matrix.run(out/TARGETS[name],name,flags,raw,root)
        if "status" not in observed or observed["status"]<0:
            raise ValueError((name,i,observed))
        yield f"{name}/cli-{i}",dict(args=flags,stdin=digest(raw),status=observed["status"],
                                      streams=fingerprint(observed))


def network(app, root):
    for mode, name, path in (("web","rust-book","/"),("static","mongoose","/hello.html")):
        with server([app,mode],root) as client:
            code, length, data = http_result(client,path)
        if code != 200 or data != (root/"hello.html").read_bytes() or length != len(data):
            raise ValueError((name,code,length))
        yield name, data
    with server([app,"jobs"],root) as client, client.makefile("rb") as stream:
        data = b""
        for message,n in ((b"put 3 0 60 3\r\nabc\r\n",1),(b"reserve\r\n",2),(b"delete 1\r\n",1)):
            client.sendall(message)
            data += b"".join(stream.readline() for _ in range(n))
    if data != b"INSERTED 1\r\nRESERVED 1 3\r\nabc\r\nDELETED\r\n":
        raise ValueError(data)
    yield "beanstalkd", data


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def fingerprint(value):
    return digest(json.dumps(value,sort_keys=True,separators=(",",":")).encode())


def proof(mac):
    if (mac["mode"]!="mac" or not mac["complete"] or mac["revision"]!=REV or
            mac["targets"]!=TARGETS or set(mac["builds"])!=set(TARGETS.values()) or
            mac["gate"]["sha256"]!=mac["compiler"] or mac["gate"]["commit"]!=REV or
            len(mac["cases"])!=(397 if "fixtures/000002.ldb" in mac["manifest"] else 35) or
            not all(b["expected"] for b in mac["builds"].values()) or
            {k.split("/")[0] for k in mac["cases"]}!=set(TARGETS) or
            any("error" in v for v in mac["cases"].values())):
        raise ValueError("incomplete macOS result")
    return dict(mode=mac["mode"],compiler=mac["compiler"],gate=mac["gate"]["gate"],revision=REV,targets=fingerprint(TARGETS),
                inputs=fingerprint(mac["manifest"]),cases={k:fingerprint(v) for k,v in mac["cases"].items()})


def probe(out, root):
    results = {}
    extended = (root/"000002.ldb").is_file()
    all_cases = list(cases())
    if extended:
        all_cases.extend(extra_cases())
    for i, (name, flags, stdin, outputs) in enumerate(all_cases):
        app = out/TARGETS[name]
        for file in outputs:
            (root/file).unlink(missing_ok=True)
        p = subprocess.run([app,*flags], input=stdin, cwd=root, capture_output=True, timeout=90)
        stdout = p.stdout
        if p.returncode or p.stderr:
            results[f"{name}/{i}"] = dict(error=p.returncode, diagnostic=repr(p.stderr[:240]))
            continue
        if name == "mapreduce":
            stdout = canonical(name,(0,stdout,b""),root)[1]
        if name in ("minigzip","pigz"):
            content = (root/outputs[0]).read_bytes()
            plain = gzip.decompress(content) if outputs[0].endswith(".gz") else content
            if plain != (root/"blob").read_bytes():
                raise ValueError("invalid compressed member")
        if not stdout and not outputs:
            raise ValueError("empty portability oracle: " + name)
        results[f"{name}/{i}"] = dict(args=flags, stdin=digest(stdin), stdout=digest(stdout),
            files={f:sha256_file(root/f) for f in outputs})
    for name, data in network(out/"service",root):
        results[name+"/loopback"] = dict(response=digest(data))
    if extended:
        results.update(effects(out,root))
    if len(results)!=(397 if extended else 35) or {k.split("/")[0] for k in results}!=TARGETS.keys():
        raise ValueError("missing program")
    return results


def manifest_of(bundle):
    return {p.relative_to(bundle).as_posix(): sha256_file(p) for folder in ("bench","scripts","fixtures","conformance")
            for p in sorted((bundle/folder).rglob("*")) if p.is_file() and "__pycache__" not in p.parts}


def run(work, mode, expected_sha, golden=None):
    os.environ["LC_ALL"] = "C"
    os.environ["TZ"] = "UTC"
    os.environ.pop("IGNORE_CASE",None)
    if (platform.system(), platform.machine()) != HOSTS[mode]:
        raise ValueError("wrong platform for " + mode)
    compiler = work / "target/release/kovenc"
    gate = {}
    if mode == "mac":
        compiler,gate = verified(work,frozen=True)
    elif mode == "arm-check":
        if not expected_sha or sha256_file(compiler) != expected_sha:
            raise ValueError("ARM compiler differs from its build receipt")
    else:
        compiler,gate = verified(work,frozen=True,linux=True)
    bundle = ROOT
    out = Path(tempfile.mkdtemp(dir=bundle, prefix=mode+"-"))
    print(out,flush=True)
    manifest = manifest_of(bundle)
    report = dict(revision=REV, mode=mode, platform=platform.platform(), compiler=sha256_file(compiler),
                  manifest=manifest, gate=gate, builds={}, targets=TARGETS, complete=False)
    oracle = None
    if mode != "mac":
        oracle = (json.loads(golden.read_text()) if golden else proof(json.loads((bundle/"mac.json").read_text())))
        if (fingerprint(manifest)!=oracle["inputs"] or fingerprint(TARGETS)!=oracle["targets"] or
                oracle["mode"]!="mac" or oracle["revision"]!=REV or not oracle["cases"]):
            raise ValueError("bad bundle or oracle")
    for app in sorted(set(TARGETS.values())):
        args = build_args(app)
        check_args = args[:2] if args[0] == "--project" else args
        checked = subprocess.run([compiler,"check",*check_args],capture_output=True,timeout=180)
        built = subprocess.run([compiler,"build",*args,"-o",out/app],capture_output=True,timeout=240)
        blocked = (built.returncode == (1 if args[0] == "--project" else 2) and
                   b"unsupported native host: aarch64-linux" in built.stderr and not (out/app).exists())
        ok = (checked.returncode == 0 and not checked.stderr and
              (blocked if mode == "arm-check" else built.returncode == 0 and (out/app).is_file()))
        report["builds"][app] = dict(check=checked.returncode, status=built.returncode,
            diagnostic=(checked.stderr+built.stderr).decode(errors="replace")[:500], expected=ok,
            sha256=sha256_file(out/app) if (out/app).is_file() else None)
        print(app,checked.returncode,built.returncode,ok,flush=True)
        write_json_atomic(out/"receipt.json",report)
    good = all(v["expected"] for v in report["builds"].values())
    if mode != "arm-check" and good:
        with tempfile.TemporaryDirectory(dir=out) as root:
            data = Path(root)/"data"
            shutil.copytree(bundle/"fixtures",data)
            report["cases"] = probe(out,data)
        good = all("error" not in v for v in report["cases"].values())
        if oracle:
            report["differences"] = sorted(k for k in set(oracle["cases"])|set(report["cases"])
                                            if k not in report["cases"] or fingerprint(report["cases"][k])!=oracle["cases"].get(k))
            good = good and not report["differences"]
        print(len(report["cases"]), "probes", report.get("differences", []))
    if manifest!=manifest_of(bundle) or sha256_file(compiler)!=report["compiler"]:
        raise ValueError("fixture or compiler changed")
    report["complete"] = good
    write_json_atomic(out/"receipt.json", report)
    if mode == "mac" and good:
        write_json_atomic(bundle/"mac.json", report)
        write_json_atomic(bundle/"golden.json",proof(report))
    return int(not good)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("mode", choices=["pack", *HOSTS])
    parser.add_argument("work", type=Path)
    parser.add_argument("--destination", type=Path)
    parser.add_argument("--arm-sha")
    parser.add_argument("--seed",type=Path)
    parser.add_argument("--golden",type=Path)
    opts = parser.parse_args()
    if opts.mode == "pack":
        pack(opts.work.resolve(), opts.destination.resolve(), opts.seed)
    else:
        raise SystemExit(run(opts.work.resolve(),opts.mode,opts.arm_sha,opts.golden))
