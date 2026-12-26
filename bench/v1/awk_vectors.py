"""Replay GoAWK's embedded interpreter tables through both native CLIs."""
import base64
from collections import Counter
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile

from baseline import HERE, build, sha256_file, sources
from candidate import REV, candidate as candidate_compiler
from bench_run import write_json_atomic
from corpora import execute, describe, digest, awk_error, needs_bytes

TEMPLATE = HERE/"fixtures/goawk/vectors_test.go"


def export(up, out):
    root = out/"goawk-source"
    shutil.copytree(up/"goawk", root, ignore=shutil.ignore_patterns(".git"))
    tests = root/"interp/interp_test.go"
    text = tests.read_text()
    fixture = TEMPLATE.read_text()
    for name in ("TestInterp", "TestExit", "TestCharsMode"):
        start = text.index("\n", text.index(f"func {name}(t *testing.T) {{"))
        end = text.index("\n\tfor _, test := range tests {", start)
        marker = "// DECLARATIONS:"+name
        if fixture.count(marker)!=1:
            raise ValueError(marker)
        fixture = fixture.replace(marker, text[start:end])
    generated = root/"interp/v1_export_test.go"
    generated.write_text(fixture)
    data = out/"vectors.json"
    env = dict(os.environ, KOVEN_VECTORS=str(data), GOPROXY="off", GOTOOLCHAIN="local")
    subprocess.run(["go","test","-count=1","-run","^TestV1Vectors$","./interp"],env=env,cwd=root,check=True)
    return json.loads(data.read_bytes()), dict(source=sha256_file(tests),template=sha256_file(TEMPLATE),
                                              fixture=sha256_file(generated),vectors=sha256_file(data))


def materialize(rows):
    seen = Counter()
    for i,row in enumerate(rows):
        group = row["Group"]
        seen[group] += 1
        src,stdin,want = [base64.b64decode(row[k]) for k in ("Src","Input","Output")]
        reason = row["Skip"]
        # The original package already runs these shell process-status
        # probes. They have no pure CLI equivalent in the V1 interpreter.
        if b"/bin/kill" in src:
            reason = "requires observing a child terminated by a signal"
        yield f"{group}/{i:03}", src, stdin, want, row["Error"].encode(), row["Status"], row["Args"] or [], reason
    if seen != {"interp":712,"csv":71,"exit":9,"chars":23,"newline":6}:
        raise ValueError(seen)


def evaluate(exe, folder, src, flags, stdin):
    folder.mkdir(exist_ok=True)
    (folder/"program.awk").write_bytes(src)
    return execute([exe,*flags,"-f","program.awk"],folder,stdin)


def golden(group, result, output, error, status):
    code,out,err = result
    if error:
        # A GoAWK CLI parse error has a file prefix and a source excerpt.
        # Keep its position and message, compare all bytes separately.
        return code == 1 and awk_error(err, "program.awk") == error
    data = out+err
    if group != "newline":
        data = data.replace(b"\r\n",b"\n")
    return code == status and data == output


def replay(data, folder, exe, match=""):
    rows = {}
    for key,src,stdin,want,error,status,flags,reason in materialize(data):
        if match and not re.search(match,key):
            continue
        info = dict(program=digest(src),stdin=digest(stdin),output=digest(want),diagnostic=digest(error),
                    expected_status=status,flags=flags)
        if reason:
            info.update(skip=reason)
        else:
            result = evaluate(exe,folder/key.replace("/","-"),src,flags,stdin)
            group = key.split("/")[0]
            info.update(actual=describe(result),golden=golden(group,result,want,error,status))
            device = b'"/dev/full"' in src and exe.name=="goawk" and result[0]==0 and b"file operation failed" in result[2]
            if needs_bytes(result) or device:
                local = folder/key.replace("/","-")
                transport = "host_awk.py" if device else "host_io.py"
                info["transport"] = transport
                relay = execute([sys.executable,HERE/transport,exe,*flags,"-f","program.awk"],local,stdin)
                info.update(adapter=describe(relay),adapter_golden=golden(group,relay,want,error,status))
        rows[key] = info
    return rows


def probes(out, ref, exe):
    cases = [
        ("exit", 'function f(){exit 7} BEGIN{exit f()}',b"",[],7),
        ("next", 'function f(){next} function g(){return f()} {g();print "oops"}',b"1\n",[],0),
        ("assign", 'function f(){exit 9} BEGIN{x=3; x=f()} END {print x}',b"",[],9),
        ("arithmetic", 'function f(){exit 7} BEGIN{print 1/f()}',b"",[],7),
        ("overload", 'BEGIN {print sqrt(4,6)}',b"",[],1),
        ("split-target", 'BEGIN {print split("abc","x")}',b"",[],1),
        ("absent", 'BEGIN {print atan2(1)}',b"",[],1),
        ("header", '{print @"header"}',b"x,header\n1,2\n",["-i","csv header"],0),
        ("files", '{print @"a", @"b"}',b"",["-i","csv header"],0),
        ("records", r'BEGIN{RS="^Ax*\n"} END{print NR}',b"A\nA\nA\n",[],0),
        ("empty", r'BEGIN{RS="[a-z]*"} END{print NR}',b"Ax\nAx\nAx\n",[],0),
    ]
    for key, program, data, flags, status in cases:
        rows=[]
        for side,app in (("upstream",ref),("koven",exe)):
            root=out/side/("probe-"+key)
            root.mkdir(parents=True)
            files=[]
            if key == "files":
                (root/"one").write_bytes(b"a,b\nA1,B1\n")
                (root/"two").write_bytes(b"b,c\nB2,C2\n")
                files=["one","two"]
            rows.append(execute([app,*flags,program,*files],root,data))
        yield key,dict(match=rows[0][0]==status and rows[0]==rows[1],
                       reference=describe(rows[0]),candidate=describe(rows[1]))


def main():
    root = Path(sys.argv[1]).resolve()
    out = Path(tempfile.mkdtemp(dir=root,prefix="awk-vectors-"))
    print(out,flush=True)
    up = root/"upstream"
    ref,exe = up/"bin/goawk",out/"goawk"
    compiler = candidate_compiler(root)
    data,proof = export(up,out)
    report = dict(source=build(compiler,"goawk",exe),revision=REV,compiler=sha256_file(compiler),
                  driver=sha256_file(Path(__file__)),harness=sha256_file(HERE/"corpora.py"),proof=proof,
                  transport={name:sha256_file(HERE/name) for name in ("host_io.py","host_awk.py")},
                  reference=sha256_file(ref),binary=sha256_file(exe))
    for key,tool in [("upstream",ref),("koven",exe)]:
        folder = out/key
        folder.mkdir()
        report[key] = replay(data,folder,tool)
    summary = Counter()
    for name,ref_entry in report["upstream"].items():
        entry = report["koven"][name]
        if "skip" in ref_entry:
            summary["skip"] += 1
            continue
        entry["exact"] = entry["actual"] == ref_entry["actual"] and entry["actual"]["status"] is not None
        entry["match"] = bool(ref_entry["golden"] and entry["golden"] and entry["exact"])
        if "adapter" in entry:
            entry["adapted"] = bool(ref_entry["golden"] and entry["adapter_golden"]
                                     and entry["adapter"] == ref_entry["actual"])
        summary["match" if entry["match"] else "different" if ref_entry["golden"] else "reference"] += 1
    if (report["source"] != sources("goawk") or report["compiler"] != sha256_file(candidate_compiler(root))
            or sha256_file(ref)!=report["reference"] or sha256_file(exe)!=report["binary"]):
        raise ValueError("input changed")
    report["extra"] = dict(probes(out,ref,exe))
    print("extra failures", [k for k,e in report["extra"].items() if not e["match"]])
    print(summary)
    write_json_atomic(out/"comparison.json",report)
    return int(bool(summary["different"] or summary["reference"]) or any(not x["match"] for x in report["extra"].values()))


if __name__ == "__main__":
    sys.exit(main())
