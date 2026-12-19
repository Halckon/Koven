#!/usr/bin/env python3
"""SPEC-0977：所有权影子对照门禁。

对 git 跟踪的每个用户 `.ko`（标准库源码除外）在 `KOVEN_OWNERSHIP_SHADOW=1` 下运行
`kovenc check`，汇总影子报告。任何分歧（静默丢失、内核更严、区间不同、内核失败）、进程崩溃、
报告格式与计数不符，或整个语料没有对照到任何函数时失败。范围外与前端不支持只计数。
"""

import argparse
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
import os
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
PREFIX = "ownership-shadow: "
SWITCH = "KOVEN_OWNERSHIP_SHADOW"
SUMMARY = re.compile(
    r"functions=(\d+) agree=(\d+) divergences=(\d+) out_of_scope=(\d+) frontend_unsupported=(\d+)"
)
NOT_COMPARED = "not compared (no ordinary ownership check ran)"
# 逐函数行：`<文件:行:列> <函数名> <结论> ...`；分歧结论见 lang-cli 的 ownership_shadow::render。
DIVERGENCE_KINDS = (
    "silent-loss",
    "kernel-stricter",
    "span-differs",
    "code-differs",
    "conflict-differs",
    "kernel-failed",
)
STANDARD_SOURCES = "crates/lang-std/"
# `kovenc check` 的内部或操作错误退出码（诊断为 1，panic 为 101）。
OPERATIONAL_FAILURE = 2
# check 约定的全部退出码：0 干净、1 有诊断、2 内部或操作错误；其余一律视为门禁失败。
KNOWN_EXIT_CODES = (0, 1, OPERATIONAL_FAILURE)


@dataclass
class Report:
    """一次 `kovenc check` 的影子报告。"""

    not_compared: bool = False
    functions: int = 0
    agree: int = 0
    out_of_scope: int = 0
    frontend_unsupported: int = 0
    divergences: list[str] = field(default_factory=list)
    # 范围外函数的 `(函数名, 原因)`，供随机差分按原因计数并识别被测函数。
    scoped: list[tuple[str, str]] = field(default_factory=list)


@dataclass
class Totals:
    files: int = 0
    functions: int = 0
    agree: int = 0
    out_of_scope: int = 0
    frontend_unsupported: int = 0
    not_compared: int = 0
    no_report: int = 0


def parse(stderr):
    """解析 stderr 中的影子报告；没有报告（词法、语法或装配阶段即失败）时返回 None。

    摘要格式不认识，或摘要计数与逐条行不一致时抛出 ValueError：报告格式变化不能被当成零分歧。
    """
    lines = [line[len(PREFIX):] for line in stderr.splitlines() if line.startswith(PREFIX)]
    if not lines:
        return None
    head, details = lines[0], lines[1:]
    if head == NOT_COMPARED:
        if details:
            raise ValueError(f"unexpected lines after '{NOT_COMPARED}'")
        return Report(not_compared=True)
    match = SUMMARY.fullmatch(head)
    if match is None:
        raise ValueError(f"unrecognised shadow summary: {head!r}")
    functions, agree, divergences, out_of_scope, unsupported = map(int, match.groups())
    report = Report(functions=functions, agree=agree, out_of_scope=out_of_scope,
                    frontend_unsupported=unsupported)
    scoped = 0
    for detail in details:
        # 位置串与函数名都不含空格（标识符无空格；git 跟踪的 `.ko` 路径不含空格）。前提被打破时
        # 结论字段取错，会落到下面的 ValueError 而失败，不会漏掉分歧。
        parts = detail.split(" ", 3)
        kind = parts[2] if len(parts) > 2 else ""
        if kind in DIVERGENCE_KINDS:
            report.divergences.append(detail)
        elif kind == "out-of-scope":
            scoped += 1
            report.scoped.append((parts[1], parts[3] if len(parts) > 3 else ""))
        else:
            raise ValueError(f"unrecognised shadow line: {detail!r}")
    counted = (len(report.divergences), scoped, agree + len(report.divergences) + scoped + unsupported)
    if counted != (divergences, out_of_scope, functions):
        raise ValueError(f"shadow summary does not match its lines: {head!r}")
    return report


def shadow_environment(base):
    """在给定环境上打开影子对照；开关值必须恰为 `1`。"""
    environment = dict(base)
    environment[SWITCH] = "1"
    return environment


def crashed(result):
    """信号终止、Rust panic 退出码或 panic 文本均视为崩溃；诊断退出码 1 不是。"""
    return result.returncode < 0 or result.returncode == 101 or "panicked at" in result.stderr


def run_one(cli, name, root, environment):
    return subprocess.run([str(cli), "check", name], cwd=root, env=environment,
                          capture_output=True, text=True, timeout=120)


def check(cli, files, root, jobs=1):
    """并行运行、按文件顺序汇总；返回 `(Totals, failures)`，failures 为人可读的失败描述。"""
    totals, failures = Totals(), []
    environment = shadow_environment(os.environ)
    with ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
        results = list(pool.map(lambda name: run_one(cli, name, root, environment), files))
    for name, result in zip(files, results):
        totals.files += 1
        if crashed(result):
            failures.append(f"{name}: kovenc crashed (exit {result.returncode})")
            continue
        if result.returncode not in KNOWN_EXIT_CODES:
            failures.append(f"{name}: unexpected kovenc check exit {result.returncode}")
            continue
        try:
            report = parse(result.stderr)
        except ValueError as error:
            failures.append(f"{name}: {error}")
            continue
        if result.returncode == OPERATIONAL_FAILURE and (report is None or report.not_compared):
            # 内部或操作错误发生在对照完成之前，可能掩盖所有权阶段的 ICE。
            failures.append(f"{name}: kovenc check failed operationally before the comparison "
                            f"(exit {result.returncode}): {result.stderr.strip()[-200:]}")
            continue
        if report is None:
            totals.no_report += 1
            continue
        if report.not_compared:
            totals.not_compared += 1
            continue
        totals.functions += report.functions
        totals.agree += report.agree
        totals.out_of_scope += report.out_of_scope
        totals.frontend_unsupported += report.frontend_unsupported
        failures.extend(f"{name}: {line}" for line in report.divergences)
    if totals.functions == 0:
        failures.append("shadow comparison checked no function; the switch or report is broken")
    return totals, failures


def corpus(paths):
    """待检文件：`.ko` 用户源码，排除标准库源码，按路径排序。"""
    return sorted(p for p in paths if p.endswith(".ko") and not p.startswith(STANDARD_SOURCES))


def tracked_sources(root):
    listed = subprocess.run(["git", "ls-files", "-z", "*.ko"], cwd=root, check=True,
                            capture_output=True, text=True)
    return corpus(path for path in listed.stdout.split("\0") if path)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/debug/kovenc")
    parser.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
    arguments = parser.parse_args()
    totals, failures = check(arguments.cli.resolve(strict=True), tracked_sources(ROOT), ROOT,
                             arguments.jobs)
    print(
        f"ownership shadow: files={totals.files} functions={totals.functions} agree={totals.agree} "
        f"out_of_scope={totals.out_of_scope} frontend_unsupported={totals.frontend_unsupported} "
        f"not_compared={totals.not_compared} no_report={totals.no_report} divergences_or_errors={len(failures)}"
    )
    for failure in failures:
        print(f"FAIL {failure}")
    raise SystemExit(1 if failures else 0)
