"""Validate the repair compiler independently of the frozen input identity."""
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile

from baseline import REV as FROZEN, sha256_file, verified
from check import write_json_atomic

REV = os.environ.get("REPAIR_REV")


def candidate(work):
    compiler, gate = verified(work, linux=True)
    source = subprocess.check_output(["git", "-C", work / "source", "rev-parse", "HEAD"], text=True).strip()
    if gate["commit"] != REV or source != REV:
        raise ValueError("compiler or conformance revision changed")
    return compiler


def main():
    from portable import TARGETS, fingerprint, manifest_of, probe
    from baseline import build_args
    work = Path(os.environ["WORK"])
    out = Path(os.environ["EVIDENCE"])
    if (platform.system(), platform.machine(), os.environ["RUNNER_ARCH"]) != ("Linux", "x86_64", "X64"):
        raise ValueError("expected native Linux x86_64")
    compiler = candidate(work)
    identity = sha256_file(compiler)
    bundle = work / "bundle"
    oracle = json.loads(Path("oracle/bench/v1/fixtures/portable/golden.json").read_text())
    manifest = manifest_of(bundle)
    if (oracle["revision"] != FROZEN or oracle["mode"] != "mac" or
            fingerprint(manifest) != oracle["inputs"] or fingerprint(TARGETS) != oracle["targets"]):
        raise ValueError("frozen corpus or target mapping changed")
    report = dict(validation=os.environ["GITHUB_SHA"], run=os.environ["GITHUB_RUN_ID"],
                  revision=REV, compiler=identity, inputs=oracle["inputs"], reference=FROZEN,
                  platform=platform.platform(), builds={}, cases={}, complete=False)
    root = work / "apps"
    root.mkdir()
    for name in sorted(set(TARGETS.values())):
        args = build_args(name)
        check = args[:2] if args[0] == "--project" else args
        for cmd in (["check", *check], ["build", *args, "-o", root / name]):
            p = subprocess.run([compiler, *cmd], capture_output=True, timeout=240)
            if p.returncode or p.stderr:
                raise ValueError((name, p.returncode, p.stderr[:600]))
        report["builds"][name] = sha256_file(root / name)
        print("built", name, flush=True)
        write_json_atomic(out / "native.json", report)
    with tempfile.TemporaryDirectory(dir=work) as tmp:
        data = Path(tmp) / "data"
        shutil.copytree(bundle / "fixtures", data)
        report["cases"] = {k: fingerprint(v) for k, v in probe(root, data).items()}
    report["differences"] = sorted(k for k in report["cases"].keys() | oracle["cases"].keys()
                                   if report["cases"].get(k) != oracle["cases"].get(k))
    report["complete"] = (not report["differences"] and len(report["builds"]) == 24
                          and len(report["cases"]) == 397 and manifest == manifest_of(bundle)
                          and sha256_file(compiler) == identity)
    write_json_atomic(out / "native.json", report)
    print(len(report["cases"]), "cases", report["differences"][:20])
    if not report["complete"]:
        raise ValueError("candidate regression")


if __name__ == "__main__":
    main()
