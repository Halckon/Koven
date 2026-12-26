"""Check the frozen diagnostic stage and a successful alternative independently."""
from hashlib import sha256
import math
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile

from baseline import HERE, REV, build, frozen, sources
from check import execute, sha256_file, write_json_atomic
from projects import log_record
from repro_cases import DESIGN, NUMERIC, OUTPUTS, REJECTIONS, RUNTIME, inventory, rejection

ROOT = HERE / "repro"
SUCCESS = (0, b"", b"")


def artifacts(compiler, src, exe):
    check = execute([compiler, "check", src])
    native = execute([compiler, "build", src, "-o", exe])
    result = dict(source=sha256_file(src), check_exit=check[0], build_exit=native[0],
                  check_diagnostic=check[2].decode(errors="replace"),
                  build_diagnostic=native[2].decode(errors="replace"))
    return result, check, native


def run_case(compiler, src, exe, expected):
    result, check, native = artifacts(compiler, src, exe)
    if check != SUCCESS or native != SUCCESS or not exe.is_file():
        raise ValueError((src, check, native))
    actual = execute([exe])
    target = (expected+"\n").encode()
    result.update(matches=actual == (0,target,b""), output=actual[1].decode(errors="replace"),
                  status=actual[0], binary=sha256_file(exe))
    return result


def runtime_case(name, exe, variant):
    if name == "line_end":
        data = (b"x",b"x\n",b"x\r\n")
        lines = [execute([exe], blob) for blob in data]
        want = [(0, str(len(s)).encode()+b"\n" if variant else b"x\n", b"") for s in data]
        return dict(matches=lines == want, observed=[repr(x) for x in lines])
    if name != "interleaved":
        raise ValueError(name)
    broken = 0
    trials = 20
    for _ in range(trials):
        code, data, err = execute([exe])
        if code or err or data.count(b"a") != 1000 or data.count(b"b") != 1000:
            raise ValueError("unexpected worker failure")
        broken += sorted(data.splitlines()) != [b"a"]*1000+[b"b"]*1000
        if variant and data != b"b\n"*1000+b"a\n"*1000:
            raise ValueError("buffered output failed")
    # A schedule is not deterministic. Only the serialized version is a gate.
    return dict(matches=broken == 0 if variant else None, interleaved_runs=broken, trials=trials)


def diagnoses(compiler, out):
    direct = sorted([*ROOT.glob("*.ko"), *(ROOT/"extended").glob("*.ko")])
    alternatives = sorted((ROOT/"alternatives").glob("*.ko"))
    inventory(direct, REJECTIONS.keys() | RUNTIME)
    inventory(alternatives, OUTPUTS.keys() | RUNTIME)
    if set(OUTPUTS) | NUMERIC != REJECTIONS.keys() or set(OUTPUTS) & NUMERIC:
        raise ValueError("missing runnable counterpart")
    cases = {}
    for src in direct:
        name = src.stem
        exe = out / name
        result, check, native = artifacts(compiler, src, exe)
        cases[name] = result
        if name in REJECTIONS:
            phase, _, _, classification, note = REJECTIONS[name]
            result.update(phase=phase, kind=classification, context=note,
                          matches=rejection(name, check, native) and not exe.exists())
        elif check == native == SUCCESS:
            result.update(phase="runtime", kind="observation", binary=sha256_file(exe),
                          **runtime_case(name,exe,False))
        else:
            result["matches"] = False
    for src in alternatives:
        name = src.stem
        exe = out / ("alt-"+name)
        if name in RUNTIME:
            result, check, native = artifacts(compiler, src, exe)
            if check != SUCCESS or native != SUCCESS:
                raise ValueError((name,check,native))
            result.update(binary=sha256_file(exe), **runtime_case(name,exe,True))
        else:
            result = run_case(compiler,src,exe,OUTPUTS[name])
        cases[name]["alternative"] = result
    return cases


def numeric(compiler, out, cases):
    # Run the actual FFT and AWK implementations instead of copying their
    # codecs or sine series into special-purpose example programs.
    fft = out / "fft"
    src = build(compiler,"fft",fft)
    data = struct.pack("<ff",1.25,0.0)
    inp = out / "input.f32"
    target = out / "output.f32"
    inp.write_bytes(data)
    status = execute([fft,"-n","1",inp,target])
    cases["float_bits"]["alternative"] = dict(
        source=src, binary=sha256_file(fft), bits=data.hex(), output=target.read_bytes().hex(),
        matches=status == SUCCESS and data == target.read_bytes())
    awk = out / "goawk"
    src = build(compiler,"goawk",awk)
    code, text, err = execute([awk, 'BEGIN {printf "%.16f\\n", sin(1.0)}'])
    cases["sine"]["alternative"] = dict(
        source=src, binary=sha256_file(awk), value=text.decode(), target=math.sin(1),
        matches=code == 0 and not err and math.isclose(float(text), math.sin(1), rel_tol=1e-14))


def visibility(compiler, project, explicit):
    expected = []
    for parent in ("bolt","logfile"):
        for client in sorted((project/"src"/parent).glob("*.ko")):
            rel = client.relative_to(project).as_posix()
            for no,line in enumerate(client.read_text().splitlines(),1):
                for m in re.finditer(r"\blittle\(",line):
                    expected.append(("L0080",rel,no,m.start()+1))
                if explicit and line == "import binary.little":
                    expected.append(("L0149",rel,no,15))
    code, stdout, err = execute([compiler,"check","--project",project/"project.toml"])
    errors = re.findall(r"^error\[(L\d+)\] (\S+\.ko):(\d+):(\d+)-",err.decode(),re.M)
    observed = [(d,p,int(row),int(col)) for d,p,row,col in errors]
    valid = (code == 1 and not stdout and expected and sorted(observed) == sorted(expected)
             and len(errors) == err.count(b"error[") and b"panicked" not in err)
    return dict(matches=bool(valid), code=code, diagnostic=err.decode(), errors=len(observed))


def modules(compiler, up, out):
    # Rebuild two unchanged clients, then independently show that reducing
    # visibility breaks cross-package access.
    project = out / "storage"
    shutil.copytree(HERE / "storage", project)
    library = project / "src/binary/reader.ko"
    data = library.read_text()
    original = sha256_file(library)
    block, rest = data.split("public fun field(",1)
    renamed, count = re.subn(r"\bn\b","accumulator",block)
    if count != 4 or data.count("public fun little") != 1:
        raise ValueError("unexpected storage reader shape")
    db = out / "tiny.db"
    log = out / "000001.log"
    log.write_bytes(log_record(7,b"\x01\x01a\x03one\x00\x01b",2))
    subprocess.run([up/"bin/bbolt","bench","--count","8","--work","--page-size","4096",
                    "--path",db],capture_output=True,check=True,timeout=20)
    results = {}
    for side in ("initial","renamed"):
        if side == "renamed":
            library.write_text(renamed+"public fun field("+rest)
        for app,entry,program,args in [
                ("bbolt","bolt.info",up/"bin/bbolt",["info",db]),
                ("leveldb","logfile.dump",up/"level-build/leveldbutil",["dump",log])]:
            exe = out / (side+"-"+app)
            built = execute([compiler,"build","--project",project/"project.toml","--entry",entry,"-o",exe])
            if built != SUCCESS:
                raise ValueError((entry,built))
            expected = execute([program,*args])
            if expected[0] != 0 or not expected[1] or expected[2] or expected != execute([exe,*args]):
                raise ValueError((app,side,expected))
            row = results.setdefault(app,dict(client=sources(app),reference=sha256_file(program),
                                                  fixture=sha256_file(args[-1])))
            row[side] = sha256(expected[1]).hexdigest()
    changed = sha256_file(library)
    private = data.replace("public fun little","private fun little")
    library.write_text(private)
    wildcard = visibility(compiler,project,False)
    library.write_text(data)
    for parent in ("bolt","logfile"):
        for client in sorted((project/"src"/parent).glob("*.ko")):
            text = client.read_text()
            if "little(" in text:
                client.write_text(text.replace("import binary.*","import binary.*\nimport binary.little"))
    if execute([compiler,"check","--project",project/"project.toml"]) != SUCCESS:
        raise ValueError("named import is not valid before changing visibility")
    library.write_text(private)
    explicit = visibility(compiler,project,True)
    valid = (wildcard["matches"] and explicit["matches"] and explicit["errors"] > wildcard["errors"]
             and original != changed and all(v["initial"] == v["renamed"] for v in results.values()))
    return dict(clients=results, reader=original, renamed=changed, private=sha256_file(library),
                wildcard=wildcard, explicit=explicit, matches=valid)


def passed(report):
    cases = report["cases"]
    if set(cases) != REJECTIONS.keys() | RUNTIME or set(report["design"]) != set(DESIGN):
        return False
    return (report["modules"]["matches"] is True and
            set(report["modules"]["clients"]) == {"bbolt","leveldb"} and
            all(row["matches"] is True for row in report["design"].values()) and
            all(row["alternative"]["matches"] is True and
                (row["matches"] is None if name == "interleaved" else row["matches"] is True)
                for name,row in cases.items()))


def main():
    work = Path(sys.argv[1]).resolve()
    compiler = frozen(work)
    out = Path(tempfile.mkdtemp(dir=work,prefix="replay-"))
    print(out,flush=True)
    design = sorted((ROOT/"design").glob("*.ko"))
    inventory(design,DESIGN)
    report = dict(revision=REV,compiler=sha256_file(compiler),driver=sha256_file(Path(__file__)),
                  contract=sha256_file(HERE/"repro_cases.py"),cases=diagnoses(compiler,out),
                  design={s.stem:run_case(compiler,s,out/s.stem,DESIGN[s.stem]) for s in design})
    numeric(compiler,out,report["cases"])
    report["modules"] = modules(compiler,work/"upstream",out)
    if sha256_file(frozen(work)) != report["compiler"]:
        raise ValueError("frozen compiler changed during replay")
    report["passed"] = passed(report)
    write_json_atomic(out/"report.json",report)
    bad = [k for k,v in report["cases"].items() if v["matches"] is False or not v["alternative"]["matches"]]
    print(len(report["cases"]), "primary cases; mismatches",bad)
    print("serialized",report["cases"]["interleaved"]["alternative"]["interleaved_runs"],
          "concurrent",report["cases"]["interleaved"]["interleaved_runs"])
    print("design",len(design),"modules",report["modules"]["matches"],"passed",report["passed"])
    return int(not report["passed"])


if __name__ == "__main__":
    raise SystemExit(main())
