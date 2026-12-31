#!/usr/bin/env python3
"""SPEC-0977：所有权影子对照门禁。

对 git 跟踪的每个用户 `.ko`（标准库源码除外）在 `KOVEN_OWNERSHIP_SHADOW=1` 下运行
`kovenc check`，汇总影子报告。任何分歧（静默丢失、内核更严、区间不同、内核失败）、进程崩溃、
报告格式与计数不符，或整个语料没有对照到任何函数时失败。全仓语料按文件的对照状态、范围外函数身份和实际一致数防止覆盖回退。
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
# 真实程序问题的最小复现探针目录（有意包含未修复/暂缓的诊断用例），不作为影子覆盖基线语料。
SURVEY_PROBES = "bench/v1-repairs/"
# `kovenc check` 的内部或操作错误退出码（诊断为 1，panic 为 101）。
OPERATIONAL_FAILURE = 2
# check 约定的全部退出码：0 干净、1 有诊断、2 内部或操作错误；其余一律视为门禁失败。
KNOWN_EXIT_CODES = (0, 1, OPERATIONAL_FAILURE)

# SPEC-1073 的 2359 个函数，加上 SPEC-1080 的 escape 和 probe。
MIN_AGREEMENTS = 2361
# PR #1018 (SPEC-1590) 引入的 math-big fixture 中从 Result 载荷移出 MoveOnly 值的既有范围外函数；
# 内核投影暂不支持此类分量移出（general: moves a component of a value），与 PR #1015 无关。
KNOWN_EXCLUSIONS = (
    ("crates/lang-cli/tests/fixtures/math-big-1590/cases.ko", "bd",
     "general: moves a component of a value"),
    ("crates/lang-cli/tests/fixtures/math-big-1590/cases.ko", "bi",
     "general: moves a component of a value"),
    ("crates/lang-cli/tests/fixtures/math-big-1590/cases.ko", "take",
     "general: moves a component of a value"),
    ("crates/lang-cli/tests/fixtures/math-big-1590/random.ko", "bd",
     "general: moves a component of a value"),
    ("crates/lang-cli/tests/fixtures/math-big-1590/random.ko", "bi",
     "general: moves a component of a value"),
    ("crates/lang-cli/tests/fixtures/math-big-1590/random.ko", "take",
     "general: moves a component of a value"),
    ("crates/lang-cli/tests/fixtures/math-big-1590/ratio69.ko", "bd",
     "general: moves a component of a value"),
    ("crates/lang-cli/tests/fixtures/math-big-1590/ratio69.ko", "bi",
     "general: moves a component of a value"),
    ("crates/lang-cli/tests/fixtures/math-big-1590/ratio69.ko", "cut",
     "general: moves a component of a value"),
    ("crates/lang-cli/tests/fixtures/math-big-1590/ratio69.ko", "take",
     "general: moves a component of a value"),
)
# 正式前端仍报 L0164 的两个既有函数（调整分类优先级后从 KNOWN_EXCLUSIONS 迁出）：
# - crates/lang-codegen/tests/fixtures/map-provider-prerequisites/g10-borrow-return.ko: scan
# - crates/lang-codegen/tests/fixtures/mixed_borrow/inout_result_source_boundary.ko: view
KNOWN_FRONTEND_UNSUPPORTED = 2


def _sources(groups):
    return {f"{directory}/{stem}.ko" for directory, stems in groups.items() for stem in stems.split()}


# 按目录列单文件入口的确切文件名（省略 .ko），不豁免同目录的新文件。
# 包路径不符时在装配阶段停止。其余早期诊断及常量单元能进入前端，但不运行普通所有权检查。
CLEAN_UNCOMPARED = _sources({
    "conformance/probes": "q12_companion_const z15_const_double",
    "conformance/programs/text_log_summary": "main",
    "crates/lang-cli/tests/fixtures/single_file_analysis": "success",
    "crates/lang-frontend/tests/fixtures/phase1/parser-declaration-pass": "constant",
    "crates/lang-frontend/tests/ownership_constants/fixtures":
        "aborting-binary-left owned-constant-return owned-literal-return",
})
KNOWN_SKIPS = {
    "no_report": _sources({
        "crates/lang-cli/tests/fixtures/concrete-generic-value": "copyable move_only",
        "crates/lang-cli/tests/fixtures/project_basic_ownership":
            "ConstantEntry Deferred Entry InvalidConstant MovedA MovedZ TypedA TypedZ UnusedConstant "
            "UsedConstants",
        "crates/lang-codegen/tests/fixtures/unit-enum-regression-0321": "enum_payload_guide",
        "crates/lang-codegen/tests/fixtures/unit-generic-enum-0321": "two_instances",
        "crates/lang-frontend/tests/fixtures": "legacy-receiver-entry",
        "crates/lang-frontend/tests/fixtures/phase1/parser-file-pass": "multiple-declarations",
        "crates/lang-frontend/tests/fixtures/phase6/formatter-pass": "complete-file",
        "editors/textmate/tests": "highlight",
        "editors/tree-sitter/test/fixtures": "recovery representative",
        "scripts/loan_kernel/differential_cases/wrapper-origin-project": "Caller",
    }),
    "not_compared": CLEAN_UNCOMPARED | _sources({
        "conformance/probes":
            "p01_int_print p23_global_var p43_if_join_any r01_bogus_member "
            "r02_bogus_member_str s04_question_on_nullable v02_assign_chain v04_stmt_if_mixed "
            "y02_take_no_import z01_neg_invalid_int_suffix z03_neg_box_ordinary_class "
            "z04_neg_destructure_discard z05_neg_redeclare_result z19_neg_char_to_int "
            "z20_neg_discard_result z21_neg_missing_return z30_neg_equatable_ordinary_class "
            "z35_neg_destructure_non_value",
        "crates/lang-cli/tests/fixtures/control-join-0326": "mixed_if mixed_when",
        "crates/lang-cli/tests/fixtures/final-type-admission-deferred": "any_value_representation",
        "crates/lang-cli/tests/fixtures/kovenc-test/tests/audit": "count_test",
        "crates/lang-cli/tests/fixtures/local-workspace/apps/audit/src/audit": "Main",
        "crates/lang-cli/tests/fixtures/local-workspace/apps/report/src/report": "Main",
        "crates/lang-cli/tests/fixtures/log-stats/src/logs": "main",
        "crates/lang-cli/tests/fixtures/log-stats/tests/logs": "aggregate_test",
        "crates/lang-cli/tests/fixtures/single_file_analysis":
            "const_move const_typed lexer names parser typed unicode",
        "crates/lang-codegen/tests/fixtures/c5_unused_result_local": "caller",
        # 单文件缺少两个 import；ownership_shadow_cli 另外核对项目中的三个函数。
        "crates/lang-codegen/tests/fixtures/abi01_same_basename_generics/app-src/app": "Entry",
        "crates/lang-codegen/tests/fixtures/map-word-frequency-0295/known-boundary/src/q": "main",
        "crates/lang-codegen/tests/fixtures/net0_c5": "borrowed_receiver_caller",
        "crates/lang-frontend/tests/fixtures/final-admission-static-recovery-0323":
            "p16_result_q result_minimal",
        "crates/lang-frontend/tests/fixtures/final-type-admission-0319":
            "invalid_integer_for r01_bogus_member r02_bogus_member_str s04_question_on_nullable",
        "crates/lang-frontend/tests/fixtures/phase1/lexer-pass": "basic",
        "crates/lang-frontend/tests/fixtures/phase1/parser-block-pass": "destructuring sequence",
        "crates/lang-frontend/tests/fixtures/phase1/parser-declaration-pass":
            "callable-parameters function-block",
        "crates/lang-frontend/tests/fixtures/phase1/parser-expression-pass": "call-arguments precedence",
        "crates/lang-frontend/tests/fixtures/phase1/parser-file-pass":
            "class-family control-flow error-propagation",
        "crates/lang-frontend/tests/fixtures/phase1/parser-lambda-pass": "basic destructuring",
        "crates/lang-frontend/tests/fixtures/phase2/name-pass": "forward-and-generic",
        "crates/lang-frontend/tests/multifile_type_checking/package_dispatch_controls/q": "consumer",
        "editors/textmate/tests": "reserved",
        "editors/textmate/tests/corpus":
            "character-recovery declarations interpolation-recovery interpolation mode-expressions "
            "multiline-modes soft-names string-recovery unfinished-comment unfinished-interpolation "
            "unicode-crlf",
        "editors/tree-sitter/test/fixtures": "reserved",
        "scripts/loan_kernel/differential_cases/wrapper-origin-project": "Observe",
        "scripts/loan_kernel/differential_cases/wrapper-origin-project/src/app": "Wrap",
    }),
    "empty": _sources({
        "crates/lang-frontend/tests/fixtures/phase1/parser-declaration-fail": "empty",
        "crates/lang-frontend/tests/fixtures/phase2/type-pass": "nominal-interfaces",
    }),
}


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
    exclusions: list[tuple[str, str, str]] = field(default_factory=list)
    skipped: list[tuple[str, str, int]] = field(default_factory=list, repr=False)
    exit_2_with_report: list[str] = field(default_factory=list)


def expected_skip(path, status, code, root):
    """两种影子共用单文件装配及早期负例边界，不按目录整体豁免。"""
    if path in KNOWN_SKIPS[status]:
        return code == (0 if status == "empty" or path in CLEAN_UNCOMPARED else 1)
    # 前端 Phase 1/2 负例已有同名诊断黄金。Phase 3 负例仍需参与所有权对照。
    return (code == 1 and status != "empty" and path not in KNOWN_SKIPS["empty"]
            and re.fullmatch(r"crates/lang-frontend/tests/fixtures/phase[12]/[^/]+-fail/[^/]+\.ko", path) is not None
            and (root / path).with_suffix(".diag").is_file())


def coverage_failures(totals, root=ROOT):
    """仅对固定的全仓输入核对覆盖，单个程序的对照不套用语料规模。"""
    failures = []
    if totals.agree < MIN_AGREEMENTS:
        failures.append(f"shadow coverage dropped: agree={totals.agree}, minimum={MIN_AGREEMENTS}")
    if totals.frontend_unsupported > KNOWN_FRONTEND_UNSUPPORTED:
        failures.append(
            f"new frontend unsupported functions: {totals.frontend_unsupported} "
            f"(baseline={KNOWN_FRONTEND_UNSUPPORTED})"
        )
    for path, status, code in totals.skipped:
        if not expected_skip(path, status, code, root):
            failures.append(f"{path}: missing shadow comparison ({status}, exit {code})")
    extra = Counter(totals.exclusions) - Counter(KNOWN_EXCLUSIONS)
    for path, name, reason in sorted(extra.elements()):
        failures.append(f"{path}: {name} newly out of scope: {reason}")
    return failures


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
            totals.skipped.append((name, "no_report", result.returncode))
            continue
        if report.not_compared:
            totals.not_compared += 1
            totals.skipped.append((name, "not_compared", result.returncode))
            continue
        # 已有所有权报告的文件仍参与对照，另列 check 未成功的操作错误。
        if result.returncode == OPERATIONAL_FAILURE:
            totals.exit_2_with_report.append(name)
        if not report.functions:
            totals.skipped.append((name, "empty", result.returncode))
        totals.functions += report.functions
        totals.agree += report.agree
        totals.out_of_scope += report.out_of_scope
        totals.exclusions.extend((name, function, reason) for function, reason in report.scoped)
        totals.frontend_unsupported += report.frontend_unsupported
        failures.extend(f"{name}: {line}" for line in report.divergences)
    if totals.agree == 0 and not failures:
        failures.append("shadow comparison checked no function; the switch or report is broken")
    return totals, failures


def corpus(paths):
    """待检文件：`.ko` 用户源码，排除标准库源码与复现探针目录，按路径排序。"""
    return sorted(
        p for p in paths
        if p.endswith(".ko")
        and not p.startswith(STANDARD_SOURCES)
        and not p.startswith(SURVEY_PROBES)
    )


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
    failures.extend(coverage_failures(totals))
    print(
        f"ownership shadow: files={totals.files} functions={totals.functions} agree={totals.agree} "
        f"out_of_scope={totals.out_of_scope} frontend_unsupported={totals.frontend_unsupported} "
        f"not_compared={totals.not_compared} no_report={totals.no_report} divergences_or_errors={len(failures)} "
        f"exit_2_with_report={len(totals.exit_2_with_report)}"
    )
    for name in totals.exit_2_with_report:
        print(f"NOTE {name}: kovenc check exited 2 with a shadow report")
    for failure in failures:
        print(f"FAIL {failure}")
    raise SystemExit(1 if failures else 0)
