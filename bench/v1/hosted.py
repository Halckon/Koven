"""Record the exact Linux build and the outcomes of the validation branch."""
from collections import Counter
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from baseline import HERE, verified, sha256_file
from candidate import REV, candidate
from check import write_json_atomic


def extras(work, out, updated=False):
    """Recheck the new Koven programs with real loopback and pinned CLI results."""
    from hashlib import sha256
    import shutil

    from baseline import build
    from network_checks import http_extra

    compiler = candidate(work)
    _,gate = verified(work,linux=True)
    up = work/"upstream"
    source = HERE/"fixtures/lots.json"
    gold = json.loads(source.read_text())
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        root = Path(tmp)
        app = root/"ledger"
        service = root/"service"
        if updated:
            programs = work/"updated/bench/v1"
            inputs = {}
            for name, folder, entry, target in (("ledger", "text", "ledger.run", app),
                                                ("service", "network", "server.run", service)):
                project = programs / folder / "project.toml"
                inputs[name] = {str(f.relative_to(programs)): sha256_file(f)
                                for f in [project, *sorted((project.parent/"src").rglob("*.ko"))]}
                subprocess.run([compiler, "build", "--project", project, "--entry", entry, "-o", target],
                               timeout=240, check=True)
        else:
            inputs = dict(ledger=build(compiler,"ledger",app),service=build(compiler,"service",service))
        states = {}
        for key,amount in gold["samples"].items():
            prefix = "P 2024/01/01 ABC $1.00\n" if key=="quoted" else ""
            data = (prefix+"2025/03/01 Buy\n    A    "+amount+"\n"+("" if key=="explicit" else "    B\n")).encode()
            for label,args in gold["commands"].items():
                case = key+"/"+label
                entry = gold["cases"][case]
                if sha256(data).hexdigest()!=entry["input"]:
                    raise ValueError("ledger input drift")
                proc = subprocess.run([app,"--args-only","-f","-",*args],input=data,env={"TZ":"America/Chicago"},
                                      cwd=root,capture_output=True,timeout=5)
                digest = sha256(proc.stdout).hexdigest()
                states[case] = dict(digest=digest,match=proc.returncode==0 and not proc.stderr and entry["outputs"][0]==digest,
                      portable=proc.returncode==0 and not proc.stderr and entry["outputs"][1]==digest)
        for name in ("range.txt","a.txt"):
            shutil.copyfile(up/"mongoose/test/data"/name,root/name)
        web = http_extra(root,up,service)
        differences = sorted(k for k,r in states.items() if not r["match"])
        ok = (len(web)==9 and all(r["behavior_equal"] for r in web.values()) and
              len(states)==105 and set(states)==set(gold["cases"]))
        if updated:
            ok = ok and not differences
        else:
            ok = (ok and all(r["portable"] for r in states.values()) and
                  set(differences)=={"subcent/"+k for k in gold["commands"]} and len(differences)==5)
        print("HTTP",len(web),"ledger",len(states),"differences",differences)
        write_json_atomic(out/("updated-extras.json" if updated else "extras.json"),dict(revision=REV,compiler=sha256_file(compiler),gate=gate,
                    source=inputs,lots=states,differences=differences,oracle=sha256_file(source),
                    mongoose=sha256_file(up/"bin/mongoose"),web=web,ok=ok))
        return ok


def terminated(stream):
    return type(stream["status"]) is int and stream["status"]>=0


def compatible(checks):
    return all(terminated(row["reference"]) and terminated(row["candidate"]) and
               (row["match"] or row.get("adapted",False) if row["valid"] else row["differential"])
               for row in checks)


def legacy_assertion(directory, data, rc):
    """Retain the upstream failure when both readers quote the restored tube."""
    if set(data["cases"]) != {"binlog_v5"} or not data["binary_case"]["match"]:
        return False
    sides = data["cases"]["binlog_v5"]
    if rc == 0:
        return all(sides[k]["passed"] for k in ("koven", "reference"))
    if rc != 1:
        return False
    for side in ("koven", "reference"):
        log = directory/("binlog_v5-"+side+".log")
        text = log.read_text(errors="replace")
        if (sides[side]["passed"] or sides[side]["code"] != 1 or sides[side]["log"] != sha256_file(log)
                or "skipping" in text or "INSERTED 2" not in text
                or 'tube: test\n" not in "---\nid: 1\ntube: "test"\nstate: delayed' not in text
                or "1 failures; 0 errors." not in text):
            return False
    data["known_difference"] = "Both restored readers quote the tube name"
    return True


def compare(work, out, label, command, expected):
    # A comparison can produce useful evidence with exit 1. An invalid
    # reference, missing envelope or changed denominator must fail the job.
    compiler = candidate(work)
    argv = [sys.executable,HERE/(command[0]+".py"),work,*command[1:]]
    p = subprocess.run(argv,stdout=subprocess.PIPE,text=True,timeout=600)
    print(p.stdout[-1600:],flush=True)
    paths = [Path(s) for s in p.stdout.splitlines() if s.startswith(str(work)+"/") and len(s)<500]
    if not paths or p.returncode not in (0,1) or paths[0].resolve().parent!=work:
        raise ValueError((label,p.returncode))
    data = json.loads((paths[0]/"comparison.json").read_text())
    if data["revision"]!=REV or data["compiler"]!=sha256_file(compiler):
        raise ValueError("foreign build")
    if label=="vectors":
        rows = data["koven"]
        if set(rows)!=set(data["upstream"]) or len(rows)!=expected:
            raise ValueError("incomplete interpreter inputs")
        counts = Counter()
        ok = True
        for key,actual in rows.items():
            original = data["upstream"][key]
            if "skip" in original:
                ok &= original.get("skip")==actual.get("skip")
                counts["skipped"] += 1
                continue
            ok &= terminated(original["actual"]) and terminated(actual["actual"])
            if not original["golden"]:
                counts["reference"] += 1
                # An upstream CLI may emit an extra shell diagnostic.
                # Keep it outside the passing numerator in either case.
                ok &= actual["exact"] or actual["golden"]
            elif actual["match"]:
                counts["direct"] += 1
            elif actual.get("adapted"):
                counts["adapted"] += 1
            else:
                counts["different"] += 1
                ok = False
        print(label,dict(counts))
        write_json_atomic(out/(label+".json"),dict(data,runner_exit=p.returncode,counts=counts))
        return ok and len(data["extra"])==11 and counts["direct"]>=795 and all(x["match"] for x in data["extra"].values())
    rows = data["cases"]
    if label=="queue-v5":
        ok = (data["legacy"] == sha256_file(work/"extended/legacy-bin/real-1.4.6")
              and legacy_assertion(paths[0], data, p.returncode))
        write_json_atomic(out/"queue-v5.json", dict(data, runner_exit=p.returncode))
        print("Original binlog_v5 assertion", data.get("known_difference", p.returncode))
        return ok
    if label in ("queue","recovery"):
        write_json_atomic(out/(label+".json"),data)
        if label=="recovery":
            return (p.returncode==0 and set(rows)=={"reference","koven"} and data["same_writer_semantics"]
                    and all(x["match"] and x["koven_second_restart"]=="reference"
                            and x["reference_second_restart"]=="koven" for x in rows.values()))
        return (p.returncode==0 and len(rows)==expected and data["binary_case"]["match"]
                and all(k.startswith("binlog_") and k!="binlog_v5" and r["koven"]["passed"]
                        and r["reference"]["passed"] for k,r in rows.items()))
    checks = list(rows.values()) if isinstance(rows,dict) else rows
    n = len(checks)
    count = Counter("invalid" if row.get("valid") is False else
                    "match" if row["match"] else "different" for row in checks)
    if label=="bbolt":
        print("Go command leaves",data["original"]["leaf"],data["external"]["leaf"],data["staged"]["leaf"])
    print(label,n,dict(count),"runner exit",p.returncode)
    write_json_atomic(out/(label+".json"),dict(data,runner_exit=p.returncode,counts=count))
    if n!=expected:
        raise ValueError((label,n,expected))
    if label in ("goawk","jq"):
        # The portability gate is separate from reporting upstream deltas.
        valid = [v for v in checks if v["valid"]]
        ok = compatible(checks)
        print("valid",len(valid),"with adapter",sum(bool(v.get("adapted")) for v in valid))
        return ok and len(valid)>=(738 if label=="jq" else 452) and count["match"]>=(736 if label=="jq" else 446)
    return p.returncode==0 and count["match"]==n


if __name__=="__main__":
    work = Path(os.environ["WORK"]).resolve()
    out = Path(os.environ["EVIDENCE"]).resolve()
    name = sys.argv[1]
    if name in ("extras","updated"):
        ok = extras(work,out,updated=name=="updated")
    else:
        ok = compare(work,out,name,sys.argv[3:],int(sys.argv[2]))
    sys.exit(0 if ok else 1)
