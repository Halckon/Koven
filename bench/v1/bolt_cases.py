"""Reuse upstream bbolt CLI assertions and compare outputs on real Go-created files."""
import collections
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile

from baseline import HERE, build, sha256_file, sources
from candidate import REV, candidate as candidate_compiler
from check import execute, write_json_atomic


FIX = HERE / "fixtures/bbolt"
COMMANDS = "info buckets keys get inspect stats pages page check dump page_item compact bench surgery surgery_meta surgery_freelist".split()
FILTER = "^Test"
STAGE = "TestCompactCommand_Run"


INVENTORY = "64f59a218767d9b98662e4516e87cc926ec2e994e9376036c2918e6d9cf2f21a"
PAGE_SKIPS = {"TestStatsCommand_Run", "TestStatsCommand_Run_EmptyDatabase"}


def complete(tests, page, direct=False):
    skip = set() if page == 4096 else PAGE_SKIPS
    return (len(tests) == 114 and sha256("\n".join(sorted(tests)).encode()).hexdigest() == INVENTORY and
            all(state.lower() == ("skip" if name in skip else "fail" if direct and name==STAGE else "pass")
                for name,state in tests.items()))


def certified(tests, page, side, status, output):
    if side=="staged":
        return status==0 and {k:v.lower() for k,v in tests.items()}=={STAGE:"pass"}
    if side=="external":
        return status==1 and b"output exists" in output and complete(tests,page,True)
    return status==0 and complete(tests,page)


def test_filter(side):
    return "^"+STAGE+"$" if side=="staged" else FILTER


def wrong_branch(db, page):
    # Corrupt only a separator in a disposable copy. Leaf order is unchanged.
    raw = bytearray(db.read_bytes())
    active = max((0,page),key=lambda off:struct.unpack_from("<Q",raw,off+64)[0])
    root = struct.unpack_from("<Q",raw,active+32)[0]*page
    pos = root+16
    flags,delta,kn,_ = struct.unpack_from("<IIII",raw,pos)
    if flags != 1 or raw[pos+delta:pos+delta+kn] != b"data":
        raise ValueError("unexpected fixture root")
    branch = struct.unpack_from("<Q",raw,pos+delta+kn)[0]*page
    typ,n = struct.unpack_from("<HH",raw,branch+8)
    if typ != 1 or n < 2:
        raise ValueError("expected a branch with two or more children")
    item = branch+32
    off,length = struct.unpack_from("<II",raw,item)
    raw[item+off+length-1] += 1
    bad = db.with_name(db.stem+"-bad.db")
    bad.write_bytes(raw)
    return bad


def boundaries(db, size, ref, exe, report):
    bad = wrong_branch(db,size)
    a,b = (execute([program,"check",bad]) for program in (ref,exe))
    if a[0] != 1 or b"ancestor" not in a[1]:
        raise ValueError(("reference check did not detect separator",a))
    report["rejections"][bad.name] = dict(input=sha256_file(bad), exits=[a[0],b[0]],
        agreed=b == (1,b"",b"invalid value\n"), diagnostics_equal=a[1:]==b[1:])
    # Equal files can have different spellings. Run on disposable copies.
    for name in ("relative","hard","symlink","existing","dangling"):
        src = db.with_suffix(".raw-"+name)
        dest = db.with_suffix(".dest-"+name)
        absent = db.with_suffix(".missing-"+name)
        shutil.copyfile(db,src)
        path = str(dest)
        if name=="relative":
            path = str(src.parent)+"/./"+src.name
        elif name=="hard":
            os.link(src,dest)
        elif name=="symlink":
            dest.symlink_to(src)
        elif name=="existing":
            dest.write_bytes(b"keep")
        else:
            dest.symlink_to(absent)
        result = execute([exe,"get",src,"data","item00000","--format","bytes","--bytes-to",path])
        intact = sha256_file(src)==sha256_file(db) and not absent.exists()
        if name=="existing":
            intact &= dest.read_bytes()==b"keep"
        if name in ("symlink","dangling"):
            intact &= dest.is_symlink()
        report["protections"][db.name+"/bytes-"+name] = dict(exit=result[0],
            match=result[0]==1 and bool(result[2]) and intact)
    for cmd in (["get","data","inner",'k"v',"00ff","--parse-format","hex"],["keys","data","inner",'k"v'],
                ["page-item","4","0","--value-only"]):
        args = [cmd[0],db,*cmd[1:],"--format","bytes"]
        original = execute([ref,*args])
        direct = execute([exe,*args])
        relay = execute([sys.executable,HERE/"host_io.py",exe,*args])
        if original[0] or original[2] or not original[1]:
            raise ValueError("reference byte output failed")
        report["raw"][db.name+"/"+cmd[0]] = dict(expected=sha256(original[1]).hexdigest(),
            direct=direct==original,exit=direct[0],diagnostic=direct[2].decode(),forwarded=relay==original)


def suite(out, src, side, exe):
    log = out / f"{side}.jsonl"
    with log.open("wb") as f:
        res = subprocess.run(["go", "test", "-json", "-count=1", "-run", test_filter(side), "./cmd/bbolt/command"],
                             env=dict(os.environ,KOVEN_BOLT=str(exe),KOVEN_BOLT_STAGE=str(int(side=="staged"))),
                             cwd=src, stdout=f, stderr=subprocess.STDOUT)
    tests = {}
    for line in log.read_text().splitlines():
        if not line.startswith("{"):
            continue
        x = json.loads(line)
        if x.get("Test") and x["Action"] in ("pass", "fail", "skip"):
            tests[x["Test"]] = x["Action"]
    if not tests or (res.returncode and "fail" not in tests.values()):
        raise ValueError(log)
    if not certified(tests,os.sysconf("SC_PAGESIZE"),side,res.returncode,log.read_bytes()):
        raise ValueError(f"missing, failed or unexpected skipped bbolt tests: {log}")
    parents = {key.rsplit("/",1)[0] for key in tests if "/" in key}
    leaves = {k:v for k,v in tests.items() if k not in parents}
    print(side, collections.Counter(tests.values()),"leaf",collections.Counter(leaves.values()))
    return dict(status=res.returncode,tests=tests,leaf=collections.Counter(leaves.values()),log=sha256_file(log))


def inject(src):
    # No replacements in test data, expectations, or checks for DB mutation.
    base = src / "cmd/bbolt/command"
    for name in COMMANDS:
        p = base / f"command_{name}_test.go"
        s = p.read_text()
        if "command.NewRootCommand()" not in s:
            raise ValueError(p)
        s = s.replace("command.NewRootCommand()", "newProcessCommand()")
        if not any("command." in line.split("//")[0] for line in s.splitlines()):
            s = s.replace('"go.etcd.io/bbolt/cmd/bbolt/command"', '_ "go.etcd.io/bbolt/cmd/bbolt/command"')
        p.write_text(s)
    shutil.copy(FIX / "bridge_test.go", base)


def cases(empty):
    for cmd in ("info", "check", "buckets", "pages", "stats", "inspect", "stats d", "stats none",
                "page 0 1", "dump 0 1", "page 2", "page 3", "page --all"):
        yield cmd.split()
    if empty:
        yield ["check", "--from-page", "3"]
        return
    for cmd in ("keys data", "keys data --format hex", "keys data inner", 'keys data inner k"v',
                "get data item00000", "get data item01699 --format hex", "get data inner marker",
                'get data inner k"v 键', 'get data inner k"v 00ff --parse-format hex',
                "get extra small", "get data tail", "page-item 4 0", "page-item 4 0 --key-only",
                "page-item 4 0 --value-only", "page-item 4 1 --format hex", "dump 4 5"):
        yield cmd.split()


def extra_images(db, size, out, ref, exe, report):
    rows = report.setdefault("raw_meta", {})
    raw = bytearray(db.read_bytes())
    newest = max((0,size),key=lambda off:struct.unpack_from("<Q",raw,off+64)[0])
    raw[newest+72] ^= 1
    latest = db.with_suffix(".newest-bad")
    latest.write_bytes(raw)
    old,new = latest.with_suffix(".revert-a"),latest.with_suffix(".revert-b")
    a,b = (execute([app,"surgery","revert-meta-page",latest,"--output",dst])
           for app,dst in ((ref,old),(exe,new)))
    correct = view(out,old)
    same = (new.exists() and sha256_file(old)==sha256_file(new) and view(out,new)==correct)
    if a[0] or a[2] or latest.read_bytes()!=raw:
        raise ValueError((latest,a))
    rows[db.name+"/revert-latest"] = dict(match=a==b and same,source=sha256_file(latest),output_equal=same)
    for name,offsets in (("magic",[16]),("version",[20]),("checksums",[72,size+72])):
        bad = db.with_suffix("."+name)
        data = bytearray(db.read_bytes())
        for at in offsets:
            data[at] ^= 1
        bad.write_bytes(data)
        inputs = sha256_file(bad)
        for cmd in ("validate","update"):
            old,new = bad.with_suffix("."+name+"-a"),bad.with_suffix("."+name+"-b")
            a,b = (execute([app,"surgery","meta",cmd,bad,
                            *(["--meta-page","0","--output",dst] if cmd=="update" else [])])
                   for app,dst in ((ref,old),(exe,new)))
            if a[0] or a[2] or sha256_file(bad)!=inputs:
                raise ValueError((bad,a))
            same = cmd=="validate" or (new.exists() and sha256_file(old)==sha256_file(new))
            rows[db.name+"/"+cmd+"-"+name] = dict(match=a==b and same,source=inputs,output_equal=same,
                reference=repr(a)[:240],candidate=repr(b)[:240])
    original = bytearray(db.read_bytes())
    at = max((0,size),key=lambda off:struct.unpack_from("<Q",original,off+64)[0])
    entry = struct.unpack_from("<Q",original,at+32)[0]*size+32
    delta,kn = struct.unpack_from("<II",original,entry+4)
    start = entry+delta
    if original[start:start+kn]!=b"extra":
        raise ValueError("expected the second root key")
    check = report.setdefault("names",{})
    for i,name in enumerate((b"\xffxtra",b"\x7fxtra",b"e\b\f\n\t",b"e\xc3\xa9\x80x",b"e<>&z",
                             b"e\xe2\x80\xa8x",b"e\x00\x07\x0b\x1b",b"e\xc2\xa0\x7f!",b"e\xf0\x9f\x98\x80")):
        data = bytearray(original)
        data[start:start+kn] = name
        src = db.with_suffix(f".key{i}")
        src.write_bytes(data)
        for flags in (["check"],["inspect"],["buckets"],["page",str((entry-32)//size)],["stats","e"],["stats","65"]):
            a,b = (execute([app,flags[0],src,*flags[1:]]) for app in (ref,exe))
            if a[0] or a[2]:
                raise ValueError((name,flags,a))
            if flags[0]=="inspect" and a==b:
                json.loads(b[1])
            via = b
            if flags[0]=="buckets" and a!=b:
                via = execute([sys.executable,HERE/"host_io.py",exe,"buckets",src])
            check[f"{db.name}/{i}/{' '.join(flags)}"] = dict(match=a==b,forwarded=via==a,exit=b[0],
                name=name.hex(),source=sha256_file(src),reference=repr(a[1])[:300],candidate=repr(b[1])[:300])
    for tag,flags,exit_code in (("equal",["get",db,"data","inner",'k"v',"00ff","--parse-format=hex"],0),
                                ("bool",["page-item",db,"3","0","--key-only=true"],0),
                                ("internal",["get",db,"data","item00000","--format","key"],1)):
        a,b = (execute([app,*flags]) for app in (ref,exe))
        check[db.name+"/argument-"+tag] = dict(match=a[0]==b[0]==exit_code and
            (a==b if not exit_code else bool(b[2]) and not b[1]),diagnostics_equal=a[2]==b[2])
    bad_flags = ["get",db,"data","item00000","--parse-format","invalid"]
    a,b = (execute([app,*bad_flags]) for app in (ref,exe))
    msg = b"parseBytes: unsupported format: invalid"
    check[db.name+"/invalid-format"] = dict(match=a[0]==b[0]==1 and msg in a[2] and msg in b[2] and not b[1],
        diagnostics_equal=a[2]==b[2])
    for name,args in (("keys","keys data"),("leaf","page-item 3 0"),
                      ("empty","get extra small"),("value","get data tail"),("inline","get data inner marker")):
        cmd,*extra = args.split()
        a,b = (execute([app,cmd,db,*extra,"--format","redacted"]) for app in (ref,exe))
        if a[0] or a[2] or b"sha256:" not in a[1]:
            raise ValueError((name,a[0],a[2][:125],a[1][:78]))
        check[db.name+"/redact-"+name] = dict(match=a==b,expected=sha256(a[1]).hexdigest(),
            candidate=sha256(b[1]).hexdigest(),exit=b[0])


def view(out, db, mutate=False):
    result = execute([out/"verify",db,*(["append-reopen"] if mutate else [])])
    if result[0] or result[2]:
        raise ValueError((db,result[2][:400]))
    return result[1].decode().strip()


def images(db, size, out, ref, exe, report):
    want = view(out,db)
    packed = db.with_suffix(".packed")
    reference = db.with_suffix(".original")
    for app,target in ((ref,reference),(exe,packed)):
        result = execute([app,"compact","-o",target,db])
        if result[0] or result[2] or b" -> " not in result[1] or not target.exists():
            raise ValueError((db,result))
    if view(out,reference)!=want:
        raise ValueError("upstream compact changed data")
    copy = db.with_suffix(".writable")
    shutil.copyfile(packed,copy)
    got = view(out,copy,True)
    report["images"][db.name] = dict(source=want,candidate=got,match=got==want,
        before=db.stat().st_size,reference=reference.stat().st_size,packed=packed.stat().st_size,
        physical_match=sha256_file(reference)==sha256_file(packed),
        packed_sha256=sha256_file(packed),reopened=True)
    for name,flags,source in (
        ("validate",["meta","validate"],db),("revert",["revert-meta-page"],db),
        ("copy",["copy-page","--from-page","3","--to-page","2"],db),
        ("clear",["clear-page","--pageId","3"],db),
        ("update",["meta","update","--fields","root:47,pgid:90","--meta-page","1"],db),
        ("abandon",["freelist","abandon"],db),
        ("rebuild",["freelist","rebuild"],db.with_suffix(".abandon")),
    ):
        pre = sha256_file(source)
        old,new = db.with_suffix(".ref-"+name),db.with_suffix("."+name)
        a,b = (execute([app,"surgery",*flags,source,*([] if name=="validate" else ["--output",target])])
               for app,target in ((ref,old),(exe,new)))
        if a[0] or a[2] or pre!=sha256_file(source):
            raise ValueError((db,name,a))
        exact = name=="validate" or (new.exists() and sha256_file(old)==sha256_file(new))
        equivalent = exact
        if name in ("abandon","rebuild"):
            equivalent = view(out,old)==want and view(out,new)==want
        report["surgery"][db.name+"/"+name] = dict(match=a==b and equivalent,
            streams_equal=a==b,bytes_equal=exact if name!="validate" else None,source=pre,
            output=None if name=="validate" or not new.exists() else sha256_file(new),error=repr(b[2][:120]))
    # Include a dangling symlink. Checking that the destination can't be
    # read would be insufficient to protect its target from a write.
    link = db.with_suffix(".link")
    target = db.with_suffix(".sentinel")
    link.symlink_to(target)
    before = sha256_file(packed)
    for name,dest in (("existing",packed),("dangling",link)):
        result = execute([exe,"compact","-o",dest,db])
        report["protections"][db.name+"/"+name] = dict(exit=result[0],
            match=result==(1,b"",b"output exists\n") and not target.exists() and link.is_symlink()
            and sha256_file(packed)==before)


def revert(out,ref,path):
    # Roll back with the Go executable *before* the write-reopen check.
    previous = path.with_suffix(".previous")
    code,_,err = execute([ref,"surgery","revert-meta-page",path,"--output",previous])
    if code or err:
        raise ValueError((path,code,err))
    return view(out,previous)


def bench_modes(out,ref,exe,report):
    for write in ("seq","seq-nest","rnd","rnd-nest"):
        for read in ("seq","rnd"):
            name = write+"-"+read
            args = ["bench","--count","1000","--batch-size","50","--page-size","4096",
                    "--key-size","8","--value-size","32","--write-mode",write,"--read-mode",read,"--work"]
            results,prior = {},{}
            for side,app in (("reference",ref),("candidate",exe)):
                db = out/(name+"-"+side+".db")
                code,stdout,stderr = execute([app,*args,"--path",db])
                if code or b"# Write" not in stdout or b"# Read" not in stdout or b"iter mismatch" in stderr:
                    raise ValueError((name,side,code,stderr[:200]))
                prior[side] = revert(out,ref,db)
                results[side] = view(out,db,True)
            a,b = results.values()
            # The Go reference draws random keys from a time-seeded RNG.
            # Compare only counts and reopen integrity for these four runs.
            expected = ["21" if write.endswith("-nest") else "1","1000"]
            results["exact"] = a==b
            results["match"] = (a.split()[:2]==expected==b.split()[:2] and (a==b or write.startswith("rnd")))
            expected[0] = "20" if write.endswith("-nest") else "1"
            expected[1] = "950"
            results["previous"] = prior
            x,y = prior.values()
            results["match"] &= (x.split()[:2]==expected==y.split()[:2] and (x==y or write.startswith("rnd")))
            report["modes"][name] = results
    for by in (50,100):
        expected = ["0","0"] if by==100 else ["1","50"]
        pair = []
        for side,app in (("reference",ref),("candidate",exe)):
            db = out/f"batch-{by}-{side}.db"
            code,_,stderr = execute([app,"bench","--count","100","--batch-size",str(by),
                                    "--page-size","4096","--work","--path",db])
            if code:
                raise ValueError((by,side,stderr))
            pair.append([view(out,db),revert(out,ref,db)])
        report["modes"][f"batch-{by}"] = dict(match=pair[0]==pair[1] and pair[0][1].split()[:2]==expected,
            reference=pair[0],candidate=pair[1])


def main():
    work = Path(sys.argv[1]).resolve()
    out = Path(tempfile.mkdtemp(dir=work, prefix="bolt-suite-"))
    print(out, flush=True)
    up = work / "upstream/bbolt"
    ref = work / "upstream/bin/bbolt"
    compiler = candidate_compiler(work)
    exe = out / "bbolt"
    report = dict(revision=REV, compiler=sha256_file(compiler), source=build(compiler,"bbolt",exe),
                  reference=sha256_file(ref), binary=sha256_file(exe), driver=sha256_file(Path(__file__)),
                  fixtures={p.name:sha256_file(p) for p in FIX.glob("*.go")}, cases={}, inputs={})
    report.update(raw={},rejections={},adapter=sha256_file(HERE/"host_io.py"))
    report["upstream"] = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=up, text=True).strip()
    with tempfile.TemporaryDirectory() as temp:
        src = Path(temp) / "bbolt"
        src.mkdir()
        tar = subprocess.check_output(["git", "archive", report["upstream"]], cwd=up)
        subprocess.run(["tar", "-xf", "-"], cwd=src, input=tar, check=True)
        subprocess.run(["go", "build", "-o", out/"create", FIX/"create.go"], cwd=src, check=True)
        subprocess.run(["go", "build", "-o", out/"verify", FIX/"verify.go"], cwd=src, check=True)
        report["original"] = suite(out, src, "original", ref)
        inject(src)
        report["external"] = suite(out, src, "external", exe)
        report["staged"] = suite(out,src,"staged",exe)
        if report["original"]["status"] or set(report["external"]["tests"]) != set(report["original"]["tests"]):
            raise ValueError("upstream failed or test inventory changed")
    report.update(images={}, surgery={}, modes={}, protections={})
    for size in (4096, 8192, 16384):
        for empty in (True, False):
            db = out / f"{size}-{'empty' if empty else 'tree'}.db"
            subprocess.run([out/"create",db,str(size),*(["empty"] if empty else [])],check=True)
            report["inputs"][db.name] = sha256_file(db)
            for cmd in cases(empty):
                flags = [cmd[0], db, *cmd[1:]]
                a, b = (execute([program,*flags]) for program in (ref,exe))
                key = db.name+"/"+' '.join(cmd)
                if a[0] or a[2]:
                    raise ValueError((key,a))
                if a != b:
                    print(key, b[0], b[2][:150])
                report["cases"][key] = dict(match=a==b,reference=sha256(a[1]).hexdigest(),candidate=sha256(b[1]).hexdigest(),
                                             exit=b[0],stderr=b[2][:200].decode(errors="replace"))
            if not empty:
                boundaries(db,size,ref,exe,report)
                extra_images(db,size,out,ref,exe,report)
            images(db,size,out,ref,exe,report)
            if sha256_file(db) != report["inputs"][db.name]:
                raise ValueError("DB changed")
    bench_modes(out,ref,exe,report)
    if report["source"]!=sources("bbolt") or report["binary"]!=sha256_file(exe) or report["reference"]!=sha256_file(ref):
        raise ValueError("changed files")
    write_json_atomic(out / "comparison.json", report)
    rows = report["cases"]
    print(sum(v["match"] for v in rows.values()), "/", len(rows))
    print("direct bytes",sum(x["direct"] for x in report["raw"].values()),"forwarded",sum(x["forwarded"] for x in report["raw"].values()))
    for key in ("images","surgery","modes","protections","raw_meta","names"):
        items = report[key]
        print(key,sum(row["match"] for row in items.values()),len(items))
    print("bucket byte relay",sum(not v["match"] and v.get("forwarded",False) for v in report["names"].values()))
    return int(any(not x["forwarded"] or (not x["direct"] and x["exit"] != 1) for x in report["raw"].values()) or
               any(not x["agreed"] for x in report["rejections"].values()) or
               any(not row["match"] for group in ("images","surgery","modes","protections","raw_meta","names","cases")
                   for row in report[group].values() if not row.get("forwarded",False)))


if __name__ == "__main__":
    sys.exit(main())
