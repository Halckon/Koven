"""Shared checks for the frozen cross-program baseline."""
import math
import platform
import re
from pathlib import Path
import sys
import subprocess

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "scripts"))

from bench_run import sha256_file
from conformance_evidence import verify_evidence_bundle
from bench_compare import MIN_ROUNDS, noise_rules, statistics

REV = "127ac7f784cc437371824f0f7dd882f6d7856c58"


# A project entry is compiled with all its imports and the same frozen CLI.
PROJECTS = {
    "sort": ("text", "linesort.run"),
    "rg": (".", "rg.run"),
    "service": ("network", "server.run"),
    "delete-jobs": ("network", "server.deleteBatch"),
    "events": ("terminal","events.run"),
    "xsv": ("text", "csvtool.run"),
    "lox": ("text", "lox.run"),
    "minigzip": ("codec", "gzip.run"),
    "minigzip-stream": ("codec", "gzip.minigzip"),
    "unpigz": ("codec", "gzip.unpigz"),
    "png": ("codec", "png.run"),
    "bbolt": ("storage", "bolt.info"),
    "leveldb": ("storage", "logfile.dump"),
    **{name: ("text", name + ".run") for name in ("wc", "countwords", "minigrep", "ledger", "cron", "jq", "goawk")},
}


def build_args(name):
    if name in PROJECTS:
        project, entry = PROJECTS[name]
        return ["--project", HERE / project / "project.toml", "--entry", entry]
    return [HERE / (name + ".ko")]


def sources(name):
    if name in PROJECTS:
        project, _ = PROJECTS[name]
        root = HERE / project
        # The search project shares the text matcher and gzip implementation.
        roots = ("search", "text/src", "codec/src") if name == "rg" else ("src",)
        files = [root / "project.toml", *sorted(p for folder in roots
                                               for p in (root / folder).rglob("*.ko"))]
    else:
        files = build_args(name)
    return {p.relative_to(HERE).as_posix(): sha256_file(p) for p in files}


def build(compiler, name, output):
    before = sources(name)
    identity = sha256_file(compiler)
    subprocess.run([compiler, "build", *build_args(name), "-o", output], check=True)
    if sources(name) != before or sha256_file(compiler) != identity:
        raise ValueError(f"source or compiler changed while building {name}")
    return before


def harness():
    paths = [HERE / "baseline.py", ROOT / "scripts/bench_run.py", ROOT / "scripts/bench_compare.py"]
    return {path.name: sha256_file(path) for path in paths}


def validate_gate(data, digest, *, frozen=False, platform="Darwin-arm64"):
    identity = data["compiler"]
    if (not re.fullmatch("[0-9a-f]{40}", identity["commit"]) or identity["sha256"] != digest
            or (frozen and identity["commit"] != REV)):
        raise ValueError("compiler differs from the conformance baseline")
    summary = data["summary"]
    if summary["gate_passed"] is not True or data["host"]["platform"] != platform:
        raise ValueError("expected a successful gate for "+platform)
    for key,passed,count in (("probes","probe_capability_passed",199),("programs","program_run_passed",13)):
        names = [item["execution"]["name"] for item in data[key]]
        for item,name in zip(data[key],names):
            check = item["comparison"]
            if (check["name"] != name or check["gate_ok"] is not True or check["capability_passed"] is not True
                    or check["status"] not in ("pass_run","pass_abort","pass_diagnostic")):
                raise ValueError("failed or misassigned comparison: "+name)
        if (not names or len(names) != len(set(names)) or (frozen and len(names) != count)
                or len(names) != summary["total_"+key] or len(names) != summary[passed]):
            raise ValueError("incomplete conformance gate: "+key)


def verified(work, *, frozen=False, linux=False):
    compiler = work / "target/release/kovenc"
    bundle = work / ("linux-gate" if linux else "mac-full")
    gate = sha256_file(bundle/"results.json")
    # Recompute all comparisons from raw streams, including both entry modes.
    # New compilers must ship the matching conformance corpus with their gate.
    corpus = (ROOT if frozen else work/"source")/"conformance"
    data = verify_evidence_bundle(bundle,corpus/"expectations.json",corpus,require_complete=True,
                                  expected_results_sha256=gate)
    validate_gate(data,sha256_file(compiler),frozen=frozen,platform="Linux-x86_64" if linux else "Darwin-arm64")
    return compiler,dict(commit=data["compiler"]["commit"],sha256=data["compiler"]["sha256"],gate=gate)


def frozen(work):
    return verified(work,frozen=True,linux=platform.system()=='Linux')[0]


def summarize(report, programs):
    programs = list(programs)
    if len(programs) != len(set(programs)) or len(report["samples"]) != 2*MIN_ROUNDS*len(programs):
        raise ValueError("wrong number of paired measurements")
    for name in programs:
        for side in ("reference", "koven"):
            samples = [s for s in report["samples"] if s["name"] == name and s["side"] == side]
            if sorted(s["iteration"] for s in samples) != list(range(1,MIN_ROUNDS+1)):
                raise ValueError(f"missing or duplicated measurement: {name}/{side}")
            stats = {}
            for metric in ("wall_ms", "cpu_ms", "peak_rss_kib"):
                values = [s[metric] for s in samples]
                if any(type(x) not in (int,float) or not math.isfinite(x) or x < 0 for x in values):
                    raise ValueError(f"invalid measurement: {name}/{side}/{metric}")
                stats[metric] = statistics(values)
                stats[metric]["noise"] = noise_rules("run_"+metric, stats[metric])
            report["summary"][name + "/" + side] = stats
            print(name, side, stats["wall_ms"])
