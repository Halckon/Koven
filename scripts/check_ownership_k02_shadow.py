#!/usr/bin/env python3
"""ADR-0050 阶段 A（K02）：全仓用户 `.ko` 语料的 K02 多错误与公开清理事实只读影子扫描。

对 git 跟踪的每个用户 `.ko`（标准库源码除外）在一次 `kovenc check` 中
核对常规影子与 K02 的报告状态和顶层函数总数。任何分歧（verdict/diag-count/diag-order-or-span/
diag-label/cleanup/kernel-failed）、进程崩溃或报告格式错误时失败。
"""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
import os
from pathlib import Path
import re
import subprocess

if __package__:
    from . import check_ownership_shadow as general
else:
    import check_ownership_shadow as general

ROOT = general.ROOT
STANDARD_SOURCES = general.STANDARD_SOURCES
corpus = general.corpus
tracked_sources = general.tracked_sources
crashed = general.crashed
PREFIX = "ownership-shadow-k02: "
SWITCH = "KOVEN_OWNERSHIP_SHADOW_K02"
SUMMARY = re.compile(
    r"functions=(\d+) agree_diag=(\d+) agree_cleanup=(\d+) without_unit_drops=(\d+) divergences=(\d+) "
    r"out_of_scope=(\d+) frontend_unsupported=(\d+)"
)
NOT_COMPARED = general.NOT_COMPARED
DIVERGENCE_KINDS = (
    "verdict-differs",
    "diag-count-differs",
    "diag-order-or-span-differs",
    "diag-label-differs",
    "cleanup-differs",
    "kernel-failed",
)
OPERATIONAL_FAILURE = general.OPERATIONAL_FAILURE
KNOWN_EXIT_CODES = general.KNOWN_EXIT_CODES
DEFERRED = "error: check failed: ownership analysis contains deferred codegen facts"


@dataclass
class K02Report:
    not_compared: bool = False
    functions: int = 0
    agree_diag: int = 0
    agree_cleanup: int = 0
    without_unit_drops: int = 0
    out_of_scope: int = 0
    frontend_unsupported: int = 0
    divergences: list[str] = field(default_factory=list)
    out_of_scope_functions: list[tuple[str, str]] = field(default_factory=list)
    out_of_scope_reasons: Counter = field(default_factory=Counter)


@dataclass
class K02Totals:
    files: int = 0
    functions: int = 0
    agree_diag: int = 0
    agree_cleanup: int = 0
    without_unit_drops: int = 0
    out_of_scope: int = 0
    frontend_unsupported: int = 0
    not_compared: int = 0
    no_report: int = 0
    empty: int = 0
    skipped: list[tuple[str, str, int]] = field(default_factory=list, repr=False)
    out_of_scope_reasons: Counter = field(default_factory=Counter)
    exit_2_with_report: list[str] = field(default_factory=list)


def parse(stderr: str) -> K02Report | None:
    lines = [line[len(PREFIX):] for line in stderr.splitlines() if line.startswith(PREFIX)]
    if not lines:
        return None
    head, details = lines[0], lines[1:]
    if head == NOT_COMPARED:
        if details:
            raise ValueError(f"unexpected lines after '{NOT_COMPARED}'")
        return K02Report(not_compared=True)
    match = SUMMARY.fullmatch(head)
    if match is None:
        raise ValueError(f"unrecognised k02 shadow summary: {head!r}")
    functions, agree_diag, agree_cleanup, without_unit_drops, divergences, out_of_scope, unsupported = map(
        int, match.groups()
    )
    # 同一轮 Unit 的清理表整体发布。拒绝或延后时不能同时声称清理已核对。
    if agree_cleanup and (agree_diag or unsupported or without_unit_drops):
        raise ValueError(f"conflicting unit cleanup evidence: {head!r}")
    report = K02Report(
        functions=functions,
        agree_diag=agree_diag,
        agree_cleanup=agree_cleanup,
        without_unit_drops=without_unit_drops,
        out_of_scope=out_of_scope,
        frontend_unsupported=unsupported,
    )
    scoped = 0
    for detail in details:
        parts = detail.split(" ", 3)
        kind = parts[2] if len(parts) > 2 else ""
        if kind in DIVERGENCE_KINDS:
            report.divergences.append(detail)
        elif kind == "out-of-scope":
            scoped += 1
            report.out_of_scope_functions.append((parts[0], parts[1]))
            reason = parts[3] if len(parts) > 3 else ""
            report.out_of_scope_reasons[reason] += 1
        else:
            raise ValueError(f"unrecognised k02 shadow line: {detail!r}")
    counted = (
        len(report.divergences),
        scoped,
        agree_diag + agree_cleanup + without_unit_drops + len(report.divergences) + scoped + unsupported,
    )
    if counted != (divergences, out_of_scope, functions):
        raise ValueError(f"k02 shadow summary does not match its lines: {head!r}")
    return report


def k02_environment(base: dict[str, str]) -> dict[str, str]:
    env = dict(base)
    env.pop(general.SWITCH, None)
    env[SWITCH] = "1"
    return env


def run_one(cli: Path, name: str, root: Path, env: dict[str, str], *,
            json_diagnostics: bool = False) -> subprocess.CompletedProcess[str]:
    if not json_diagnostics:
        return general.run_one(cli, name, root, env)
    return subprocess.run(
        [str(cli), "--message-format=json", "check", name],
        cwd=root,
        env=env,
        capture_output=True,
        text=True,
        timeout=120,
    )


def paired_report(stderr: str) -> K02Report | None:
    """同一轮两条路径共用顶层声明。跟踪范围不同，核对分母和前端状态。"""
    original = general.parse(stderr)
    candidate = parse(stderr)
    if (original is None) != (candidate is None):
        raise ValueError("one shadow report is missing")
    if original is None:
        return None
    if original.divergences:
        raise ValueError("; ".join(original.divergences))
    if (original.not_compared != candidate.not_compared
            or original.functions != candidate.functions
            or original.frontend_unsupported != candidate.frontend_unsupported):
        raise ValueError(f"shadow coverage mismatch: general={original!r}, K02={candidate!r}")
    return candidate


def check(cli: Path, files: list[str], root: Path, jobs: int = 1) -> tuple[K02Totals, list[str]]:
    totals, failures = K02Totals(), []
    env = general.shadow_environment(k02_environment(os.environ))

    def run(name):
        try:
            return run_one(cli, name, root, env)
        except (OSError, subprocess.TimeoutExpired, UnicodeError) as error:
            return error

    with ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
        results = list(pool.map(run, files))
    for name, result in zip(files, results):
        totals.files += 1
        if isinstance(result, Exception):
            failures.append(f"{name}: cannot complete K02 check: {result}")
            continue
        if result.stdout:
            failures.append(f"{name}: unexpected kovenc check stdout")
            continue
        if crashed(result):
            failures.append(f"{name}: kovenc crashed (exit {result.returncode})")
            continue
        if result.returncode not in KNOWN_EXIT_CODES:
            failures.append(f"{name}: unexpected kovenc check exit {result.returncode}")
            continue
        try:
            report = paired_report(result.stderr)
        except ValueError as error:
            failures.append(f"{name}: {error}")
            continue
        if result.returncode == OPERATIONAL_FAILURE and report is not None and not report.not_compared:
            totals.exit_2_with_report.append(name)
        if result.returncode == OPERATIONAL_FAILURE and (
                report is None or report.not_compared or not report.functions):
            failures.append(
                f"{name}: kovenc check failed operationally before K02 comparison "
                f"(exit {result.returncode}): {result.stderr.strip()[-200:]}"
            )
            continue
        if report is None or report.not_compared or not report.functions:
            if report is None:
                status = "no_report"
                totals.no_report += 1
            elif report.not_compared:
                status = "not_compared"
                totals.not_compared += 1
            else:
                status = "empty"
                totals.empty += 1
            totals.skipped.append((name, status, result.returncode))
            if not general.expected_skip(name, status, result.returncode, root):
                failures.append(f"{name}: missing K02 comparison ({status}, exit {result.returncode})")
            continue
        # 未对照的函数也可能导致整单元拒绝。其他操作错误仍可能发生在清理核对之后。
        deferred = result.returncode == OPERATIONAL_FAILURE and DEFERRED in result.stderr.splitlines()
        if ((report.agree_cleanup and (result.returncode == 1 or deferred))
                or ((report.agree_diag or report.frontend_unsupported)
                    and (result.returncode == 0 or deferred))):
            failures.append(f"{name}: K02 evidence conflicts with check result (exit {result.returncode})")
            continue
        totals.functions += report.functions
        totals.agree_diag += report.agree_diag
        totals.agree_cleanup += report.agree_cleanup
        totals.without_unit_drops += report.without_unit_drops
        totals.out_of_scope += report.out_of_scope
        totals.frontend_unsupported += report.frontend_unsupported
        totals.out_of_scope_reasons.update(report.out_of_scope_reasons)
        failures.extend(f"{name}: {line}" for line in report.divergences)
    if (totals.agree_diag + totals.agree_cleanup) == 0 and not failures:
        failures.append("k02 shadow comparison: no verified diagnostics or cleanup")
    return totals, failures


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/debug/kovenc")
    parser.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
    parser.add_argument("--top-reasons", type=int, default=10)
    arguments = parser.parse_args()
    totals, failures = check(
        arguments.cli.resolve(strict=True),
        tracked_sources(ROOT),
        ROOT,
        arguments.jobs,
    )
    print(
        f"ownership shadow k02: files={totals.files} functions={totals.functions} "
        f"agree_diag={totals.agree_diag} agree_cleanup={totals.agree_cleanup} "
        f"without_unit_drops={totals.without_unit_drops} "
        f"out_of_scope={totals.out_of_scope} frontend_unsupported={totals.frontend_unsupported} "
        f"not_compared={totals.not_compared} no_report={totals.no_report} empty={totals.empty} "
        f"divergences_or_errors={len(failures)} exit_2_with_report={len(totals.exit_2_with_report)}"
    )
    for name, status, code in totals.skipped:
        print(f"SKIP {name}: {status}, exit {code}")
    if arguments.top_reasons > 0 and totals.out_of_scope_reasons:
        for reason, count in totals.out_of_scope_reasons.most_common(arguments.top_reasons):
            print(f"OUT_OF_SCOPE {count:4d} {reason}")
    for failure in failures[:50]:
        print(f"FAIL {failure}")
    if len(failures) > 50:
        print(f"... and {len(failures) - 50} more failures")
    raise SystemExit(1 if failures else 0)
