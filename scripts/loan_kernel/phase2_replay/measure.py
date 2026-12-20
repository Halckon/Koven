#!/usr/bin/env python3
"""一次完整语料扫描，再用三个固定用户文件交替测量 kovenc check 的影子开关。"""

import argparse
from collections import Counter, defaultdict
import csv
import json
import math
import os
from pathlib import Path
import platform
from statistics import median
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
import check_ownership_shadow as shadow
from bench_run import schedule
from e2_two_source_shadow_pilot import run_monitored_process, sha256_file

CASES = [
    "bench/workloads/map_wordfreq/main.ko",
    "conformance/programs/query_pipeline/main.ko",
    "crates/lang-codegen/tests/fixtures/mixed_borrow/external_loans.ko",
]
ROUNDS = 6


def read_replay(text, file_count, expected=None):
    """空格位表示未测量，0 才表示真实的零。初始化只统计成功到达投影入口的单元。"""
    rows = list(csv.DictReader(text.splitlines(), delimiter="\t"))
    if any(key is None or value is None or (key != "status" and value and not value.isdecimal())
           for row in rows for key, value in row.items()):
        raise ValueError("测量列必须是非负整数或空位")
    units = [r for r in rows if not r["start"]]
    if [int(r["file"]) for r in units] != list(range(file_count)):
        raise ValueError("缺失或重复的源码单元")
    functions = [{} for _ in units]
    for row in rows:
        i, status = int(row["file"]), row["status"]
        shape = tuple(row[k] for k in ("blocks", "edges", "owners", "opens", "peak"))
        if not row["start"]:
            if (status not in {"ready", "syntax", "path", "names", "types", "constants"}
                    or not row["init_ns"] or any(shape)
                    or row["tracked"] or row["projection_ns"] or row["analysis_ns"]):
                raise ValueError("无效的初始化记录")
            continue
        start = int(row["start"])
        if i >= file_count or units[i]["status"] != "ready" or start in functions[i]:
            raise ValueError("无效或重复的函数身份")
        tracked = row["tracked"]
        if (status not in {"trivial", "accept", "reject", "out_of_scope"}
                or row["init_ns"] or not row["projection_ns"]
                or bool(row["analysis_ns"]) != (status in {"accept", "reject"})
                or bool(tracked) != (status != "out_of_scope")
                or (tracked and (int(tracked) == 0) != (status == "trivial"))
                or (any(shape) and (not all(shape) or not tracked))):
            raise ValueError("测量列与函数判定不一致")
        functions[i][start] = (status, tracked, shape)
    if expected is not None and functions != expected:
        raise ValueError("重复测量的函数身份、判定或图规模不同")
    metrics = {field: [int(r[field]) for r in rows if r[field] and
                       (field != "init_ns" or r["status"] == "ready")]
               for field in ("init_ns", "projection_ns", "analysis_ns", "tracked", "blocks",
                             "edges", "owners", "opens", "peak")}
    if not metrics["analysis_ns"] or not metrics["blocks"]:
        raise ValueError("缺少分析或单图测量")
    metrics["status"] = Counter(r["status"] for r in rows)
    metrics["functions"] = functions
    return metrics


def verify_check(stdout, stderr, side):
    """仅接受无额外诊断、确实按预定开关执行的成功检查。"""
    if stdout or (side == "off" and stderr):
        raise ValueError(f"check ({side}) 产生额外输出")
    if side == "on":
        report = shadow.parse(stderr)
        if (not report or len(stderr.splitlines()) != 1 or not report.functions or
                report.agree != report.functions):
            raise ValueError(f"check 未完整对照：{stderr}")
        return report.functions


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--example", required=True, type=Path)
    parser.add_argument("--cli", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    example = str(args.example.resolve(strict=True))
    cli = str(args.cli.resolve(strict=True))
    root = shadow.ROOT
    files = shadow.tracked_sources(root)
    output = args.output
    output.mkdir(parents=True)
    manifest = dict(head=subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root,
                                                 text=True).strip(),
                    host=platform.platform(), rounds=ROUNDS, cases=CASES,
                    example_sha256=sha256_file(Path(example)), cli_sha256=sha256_file(Path(cli)),
                    sources=[(path, sha256_file(root / path)) for path in files])
    (output / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
    env = os.environ.copy()
    env.pop(shadow.SWITCH, None)

    def run(label, argv, side="off"):
        receipt = run_monitored_process(
            argv, cwd=root, env=shadow.shadow_environment(env) if side == "on" else env)
        with (output / "runs.jsonl").open("a") as log:
            print(json.dumps(dict(label=label, **receipt)), file=log)
        if receipt["timed_out"] or receipt["exit_code"]:
            raise RuntimeError(f"{label} 失败，见 {output}/runs.jsonl")
        return receipt

    full = run("corpus", [example, *files])
    data = read_replay(full["stdout"], len(files))
    print(f'corpus wall_s={full["elapsed_seconds"]:.3f} RSS_MiB={full["peak_rss_bytes"]/2**20:.3f}')
    print("status", dict(data.pop("status")))
    functions = data.pop("functions")
    expected = [functions[files.index(path)] for path in CASES]
    print("metric n p50 p90 p99 max sum")
    for name, values in data.items():
        values.sort()
        print(name, len(values), *(values[math.ceil(p * len(values) / 100) - 1]
                                   for p in (50, 90, 99, 100)), sum(values))

    samples = defaultdict(list)
    # 小样本重复量每轮总和，不把重复样本混入全量分布。
    for n in range(ROUNDS + 1):
        receipt = run(f"{n}/replay", [example, *CASES])
        repeat = read_replay(receipt["stdout"], len(CASES), expected)
        if n:
            samples[("replay", "batch")].append(receipt)
            for key in ("init_ns", "projection_ns", "analysis_ns"):
                receipt[key] = sum(repeat[key])
    for key in ("init_ns", "projection_ns", "analysis_ns"):
        values = [r[key] for r in samples[("replay", "batch")]]
        print(f"batch {key} min/median/max={min(values)}/{median(values)}/{max(values)}")
    # 预热与正式轮都保留回执和校验，只有正式轮进入摘要。
    for n, path, side in schedule(CASES, ["off", "on"], ROUNDS):
        receipt = run(f"{n}/{side}/{path}", [cli, "check", path], side)
        count = verify_check(receipt["stdout"], receipt["stderr"], side)
        if side == "on" and count != len(functions[files.index(path)]):
            raise ValueError(f"{path} 与离线投影的函数数不同")
        if n:
            samples[(path, side)].append(receipt)
    print("process switch wall_ms(min/median/max) RSS_MiB(min/median/max)")
    for (path, side), receipts in sorted(samples.items()):
        def spread(key, scale):
            values = [r[key] * scale for r in receipts]
            return "/".join(f"{f(values):.3f}" for f in (min, median, max))
        print(path, side, spread("elapsed_seconds", 1000), spread("peak_rss_bytes", 2**-20))


if __name__ == "__main__":
    main()
