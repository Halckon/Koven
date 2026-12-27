"""Check the full PLB2 product and time real queue and matrix implementations."""
import argparse
from collections import Counter
import json
import math
import os
from pathlib import Path
import subprocess
import sys

from stage import HERE, SURVEY, export_survey, stage

sys.path.insert(0, str(HERE.parents[1]/"scripts"))
from bench_run import invoke, linux_launcher, schedule, sha256_file
from bench_compare import MIN_ROUNDS, statistics, noise_rules
from check_ownership_shadow import parse, shadow_environment


def run(*args):
    result = subprocess.run(args, capture_output=True, timeout=240, check=True)
    if result.stderr:
        raise ValueError((args, result.stderr[:240]))
    return result.stdout


def check_projects(cli, folder, previous=None):
    """Keep the complete projects in shadow coverage, including unmodified modules."""
    results = {}
    # The WAL no longer needs persist(). Check the original floor on the
    # previous source set and require identical exclusions on both builds.
    floors = (73, 1031) if previous is None else (72, 1038)
    for name, minimum in (("matmul", 2), ("network", floors[0]), ("text", floors[1])):
        args = ["matmul.ko"] if name == "matmul" else ["--project", name + "/project.toml"]
        proc = subprocess.run([cli, "check", *args], cwd=folder, capture_output=True,
                              text=True, timeout=240, env=shadow_environment(os.environ))
        report = parse(proc.stderr)
        if (proc.returncode or report is None or report.not_compared or report.divergences
                or report.frontend_unsupported or report.agree < minimum):
            raise ValueError((name, proc.returncode, proc.stderr))
        if previous is not None and Counter(previous[name]["excluded"]) != Counter(report.scoped):
            raise ValueError(("shadow exclusions changed", name, report.scoped))
        results[name] = dict(functions=report.functions, agree=report.agree, excluded=report.scoped)
    return results


def main(cli, up, out, large, repository):
    out.mkdir()
    compiler = sha256_file(cli)
    current = stage(out / "candidate", repository)
    previous = check_projects(cli, stage(out / "previous", repository, base_only=True))
    original = export_survey(out / "original", repository)
    if run("git", "-C", up/"plb2", "rev-parse", "HEAD").strip() != b"1181b3b83fea52ee85a66548845f8bf92e33fb67":
        raise ValueError("unexpected PLB2 revision")
    reference = up/"bin/matmul"
    samples = out/"samples"
    run("clang", "-O2", "-I", up/"plb2/src/c", HERE/"matmul_samples.c", "-o", samples)
    programs = {}
    for tag, folder in (("old", original), ("new", current)):
        for name, args in (("matrix", [folder/"matmul.ko"]),
                           ("delete", ["--project", folder/"network/project.toml", "--entry", "server.deleteBatch"])):
            binary = out/(name+"-"+tag)
            run(cli, "build", *args, "-o", binary)
            programs[binary.name] = sha256_file(binary)
    report = dict(compiler=compiler, survey=SURVEY, reference=sha256_file(reference),
                  previous_shadow=previous, shadow=check_projects(cli, current, previous),
                  binaries=programs, matrices={}, samples=[], summary={})
    for n in (1, 2, 3, 4, 5, 6, 7, 8, 15, 16, 31, 63, 96, 127, 128, 255, 256):
        expected = run(samples, str(n)).splitlines()
        old = run(out/"matrix-old", str(n), "--dump")
        new = run(out/"matrix-new", str(n), "--dump")
        if old != new or len(expected) != n*n or len(new.splitlines()) != n*n:
            raise ValueError(("shape or order", n))
        for a, b in zip(expected, new.splitlines()):
            if not math.isclose(float(a), float(b), rel_tol=1e-12, abs_tol=1e-12):
                raise ValueError((n, a, b))
        center = run(reference, str(n))
        if run(out/"matrix-new", str(n)) != center:
            raise ValueError(("center", n))
        report["matrices"][n] = n*n
    print("matrices", len(report["matrices"]), flush=True)
    launcher = linux_launcher(out) if sys.platform == "linux" else None
    tasks = {"matrix": (["128"], run(reference, "128")), "delete": ([], b"8192 16777216\n")}
    for i, name, tag in schedule(list(tasks), ["old", "new"], MIN_ROUNDS):
        args, expected = tasks[name]
        key = name+"-"+tag
        row = invoke([str(out/key), *args], out, 90, expected, launcher=launcher)
        if not row["ok"]:
            raise ValueError((key, row))
        if i:
            report["samples"].append(dict(iteration=i, key=key, **row))
    for key, digest in programs.items():
        rows = [row for row in report["samples"] if row["key"] == key]
        if len(rows) != MIN_ROUNDS or digest != sha256_file(out/key):
            raise ValueError(key)
        report["summary"][key] = {}
        for metric in ("wall_ms", "cpu_ms", "peak_rss_kib"):
            stats = statistics([r[metric] for r in rows])
            report["summary"][key][metric] = dict(**stats, noise=noise_rules("run_"+metric, stats))
        print(key, report["summary"][key]["wall_ms"], flush=True)
    if large:
        expected = run(reference)
        if expected != b"-143.500167\n":
            raise ValueError(expected)
        report["default"] = invoke([str(out/"matrix-new")], out, 900, expected, launcher=launcher)
        if not report["default"]["ok"]:
            raise ValueError(report["default"])
    if sha256_file(cli) != compiler:
        raise ValueError("changed compiler")
    (out/"report.json").write_text(json.dumps(report, indent=2))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    parser.add_argument("upstream", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--large", action="store_true")
    parser.add_argument("--repository", type=Path, default=HERE.parents[1])
    args = parser.parse_args()
    main(args.cli.resolve(), args.upstream.resolve(), args.output.resolve(), args.large, args.repository)
