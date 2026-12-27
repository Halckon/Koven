#!/usr/bin/env python3
"""ADR-0050 阶段 A（K02）：全仓用户 `.ko` 语料的 K02 多错误与公开清理事实只读影子扫描。

对 git 跟踪的每个用户 `.ko`（标准库源码除外）在 `KOVEN_OWNERSHIP_SHADOW_K02=1` 下运行
`kovenc check`，汇总 K02 影子报告。任何分歧（verdict/diag-count/diag-order-or-span/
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

ROOT = Path(__file__).resolve().parents[1]
PREFIX = "ownership-shadow-k02: "
SWITCH = "KOVEN_OWNERSHIP_SHADOW_K02"
SUMMARY = re.compile(
    r"functions=(\d+) agree_diag=(\d+) agree_cleanup=(\d+) without_unit_drops=(\d+) divergences=(\d+) "
    r"out_of_scope=(\d+) frontend_unsupported=(\d+)"
)
NOT_COMPARED = "not compared (no ordinary ownership check ran)"
DIVERGENCE_KINDS = (
    "verdict-differs",
    "diag-count-differs",
    "diag-order-or-span-differs",
    "diag-label-differs",
    "cleanup-differs",
    "kernel-failed",
)
STANDARD_SOURCES = "crates/lang-std/"
OPERATIONAL_FAILURE = 2
KNOWN_EXIT_CODES = (0, 1, OPERATIONAL_FAILURE)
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
    env.pop("KOVEN_OWNERSHIP_SHADOW", None)
    env[SWITCH] = "1"
    return env


def crashed(result: subprocess.CompletedProcess[str]) -> bool:
    return result.returncode < 0 or result.returncode == 101 or "panicked at" in result.stderr


def run_one(cli: Path, name: str, root: Path, env: dict[str, str], *,
            json_diagnostics: bool = False) -> subprocess.CompletedProcess[str]:
    flags = ["--message-format=json"] if json_diagnostics else []
    return subprocess.run(
        [str(cli), *flags, "check", name],
        cwd=root,
        env=env,
        capture_output=True,
        text=True,
        timeout=120,
    )


def check(cli: Path, files: list[str], root: Path, jobs: int = 1) -> tuple[K02Totals, list[str]]:
    totals, failures = K02Totals(), []
    env = k02_environment(dict(os.environ))
    with ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
        results = list(pool.map(lambda name: run_one(cli, name, root, env), files))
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
            failures.append(
                f"{name}: kovenc check failed operationally before K02 comparison "
                f"(exit {result.returncode}): {result.stderr.strip()[-200:]}"
            )
            continue
        if report is None:
            totals.no_report += 1
            continue
        if report.not_compared:
            totals.not_compared += 1
            continue
        if result.returncode == OPERATIONAL_FAILURE:
            totals.exit_2_with_report.append(name)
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


def corpus(paths) -> list[str]:
    return sorted(p for p in paths if p.endswith(".ko") and not p.startswith(STANDARD_SOURCES))


def tracked_sources(root: Path) -> list[str]:
    listed = subprocess.run(
        ["git", "ls-files", "-z", "*.ko"],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    )
    return corpus(path for path in listed.stdout.split("\0") if path)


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
        f"not_compared={totals.not_compared} no_report={totals.no_report} "
        f"divergences_or_errors={len(failures)} exit_2_with_report={len(totals.exit_2_with_report)}"
    )
    if arguments.top_reasons > 0 and totals.out_of_scope_reasons:
        for reason, count in totals.out_of_scope_reasons.most_common(arguments.top_reasons):
            print(f"OUT_OF_SCOPE {count:4d} {reason}")
    for failure in failures[:50]:
        print(f"FAIL {failure}")
    if len(failures) > 50:
        print(f"... and {len(failures) - 50} more failures")
    raise SystemExit(1 if failures else 0)
