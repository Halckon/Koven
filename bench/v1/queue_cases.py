"""Run beanstalkd's C server assertions against two real loopback servers."""
import collections
import os
from hashlib import sha256
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from baseline import HERE, build, sha256_file, sources
from candidate import REV, candidate as candidate_compiler
from check import write_json_atomic
from network_checks import queue_extra


LAUNCH = HERE/"fixtures/beanstalkd/launch.h"
REVISION = "25085c5f090031fd7110613a77fd6f816681d801"


def instrument(src):
    file = src/"testserv.c"
    data = file.read_text()
    tests = re.findall(r"^cttest_(\w+)\(\)", data, re.M)
    if len(tests)!=63 or len(set(tests))!=63 or sum(x.startswith("binlog_") for x in tests)!=9:
        raise ValueError("unexpected server inventory")
    header = "static int\nmustforksrv(void)\n{"
    drain = "enter_drain_mode(SIGUSR1);"
    if data.count(header) != 1 or data.count(drain) != 1:
        raise ValueError("server launch site changed")
    # ct hides stdout from passing tests. A missing historical writer
    # must fail the wrapper even when upstream would silently skip.
    skip = 'puts("beanstalkd 1.4.6 not found, skipping");\n        exit(0);'
    if data.count(skip)!=1:
        raise ValueError("unexpected legacy skip")
    data = data.replace(skip,skip.replace("exit(0)", "exit(77)"))
    unix = '    srv.sock.fd = make_server_socket(name, NULL);'
    if data.count(unix)!=1:
        raise ValueError("unexpected Unix listener")
    data = data.replace(unix,"""    if (getenv("KOVEN_QUEUE")) {
        (void)launch_external(getenv("KOVEN_QUEUE"), path);
        assert(exist(path));
        return path;
    }
"""+unix)
    file.write_text(data.replace(header,LAUNCH.read_text()+"\n"+header+
        '\n    if (getenv("KOVEN_QUEUE")) return launch_external(getenv("KOVEN_QUEUE"), NULL);')
        .replace(drain,drain+" external_drain = 1;"))
    # ct has no test filter. Select exactly one generated registration per
    # invocation so that a failing case cannot hide the remaining ones.
    ct = src/"ct/ct.c"
    code = ct.read_text()
    call = "    runalltest(ctmaintest, n);"
    if code.count(call) != 1:
        raise ValueError("ct registration changed")
    ct.write_text(code.replace(call,'''
    const char *pick = getenv("QUEUE_TEST");
    if (pick) {
        Test *t = ctmaintest;
        while (t->f && strcmp(t->name, pick)) ++t;
        if (!t->f) return 3;
        ctmaintest[0] = *t;
        ctmaintest[1].f = 0;
    }
    runalltest(ctmaintest, n);'''))
    return tests


def legacy_bin(work, src):
    binary = work/"extended/legacy-bin/real-1.4.6"
    if not binary.is_file() or subprocess.check_output([binary,"-v"],text=True).strip()!="beanstalkd 1.4.6":
        raise ValueError("legacy binlog_v5 needs the pinned beanstalkd 1.4.6 executable")
    # Only the historical writer is a separate process chosen via PATH.
    # Force that process to listen on loopback, preserving its WAL flags.
    dest = src/"beanstalkd-1.4.6"
    dest.write_text('#!/bin/sh\nexec "$BEANSTALK_V5" -l 127.0.0.1 "$@"\n')
    dest.chmod(0o700)
    return binary


def server_env(src, name, side, exe, legacy):
    env = dict(PATH=str(src)+os.pathsep+os.environ["PATH"],QUEUE_TEST="cttest_"+name,
               BEANSTALK_V5=str(legacy))
    if side=="koven":
        env.update(KOVEN_QUEUE=str(exe),PYTHON=sys.executable,KOVEN_UNIX=str(HERE/"host_unix.py"))
    return env


def main():
    work = Path(sys.argv[1]).resolve()
    up = work/"upstream/beanstalkd"
    compiler = candidate_compiler(work)
    out = Path(tempfile.mkdtemp(dir=work,prefix="queue-suite-"))
    print(out,flush=True)
    exe = out/"service"
    report = dict(revision=REV,compiler=sha256_file(compiler),upstream=REVISION,
        driver=sha256_file(Path(__file__)),source=build(compiler,"service",exe),binary=sha256_file(exe),
        fixture=sha256_file(LAUNCH),original=sha256_file(up/"testserv.c"),cases={})
    with tempfile.TemporaryDirectory() as temp:
        src = Path(temp)
        subprocess.run(["tar","-xf","-"],cwd=src,input=subprocess.check_output(
            ["git","archive",REVISION],cwd=up),check=True)
        names = instrument(src)
        selected = [n for n in names if len(sys.argv)==2 or re.search(sys.argv[2],n)]
        legacy = legacy_bin(work,src) if "binlog_v5" in selected else None
        report["legacy"] = sha256_file(legacy) if legacy else None
        report["inventory"] = sha256("\n".join(sorted(names)).encode()).hexdigest()
        driver = src/"ct/_ctcheck"
        with (out/"build.log").open("wb") as log:
            flags = ["CFLAGS=-Wno-error=gnu-folding-constant"] if sys.platform == "darwin" else []
            subprocess.run(["make","-j2",*flags,"ct/_ctcheck"],cwd=src,check=True,stdout=log,stderr=subprocess.STDOUT)
        report["ct"] = sha256_file(driver)
        report["instrumented"] = sha256_file(src/"testserv.c")
        for name in selected:
            attempts = {}
            report["cases"][name] = attempts
            for side in ("reference","koven"):
                env = server_env(src,name,side,exe,legacy)
                r = subprocess.run([driver],cwd=src,env=env,capture_output=True,timeout=90)
                log = out/(name+"-"+side+".log")
                log.write_bytes(r.stdout+r.stderr)
                attempts[side] = dict(code=r.returncode,passed=r.returncode==0 and b"PASS" in log.read_bytes()
                    and b"skipping" not in log.read_bytes(),log=sha256_file(log),
                    transport="unix-relay" if side=="koven" and "unix" in name else "native")
            if not all(x["passed"] for x in attempts.values()):
                print(name,attempts,flush=True)
    report["transport"] = {p:sha256_file(HERE/p) for p in ("network_checks.py","services.py","host_unix.py")}
    report["binary_case"] = queue_extra(work/"upstream",out,exe)
    if report["source"]!=sources("service") or report["binary"]!=sha256_file(exe):
        raise ValueError("server changed")
    report["selected"] = sys.argv[2] if len(sys.argv)>2 else None
    write_json_atomic(out/"comparison.json",report)
    counts = collections.Counter((r["reference"]["passed"],r["koven"]["passed"]) for r in report["cases"].values())
    print(counts)
    print("binary protocol",report["binary_case"]["match"])
    return int(not report["cases"] or counts[True,True]!=len(report["cases"]) or not report["binary_case"]["match"])


if __name__ == "__main__":
    sys.exit(main())
