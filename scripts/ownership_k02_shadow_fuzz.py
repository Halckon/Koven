#!/usr/bin/env python3
"""ADR-0050 阶段 A（K02）：直线局部、整值移出、覆盖赋值与嵌套块清理的随机差分测试。

按种子确定性地生成含 `LexicalResource`（带 `deinit()`）与 `PureMoveOnly` 局部、整值移出、
共享读取、重新赋值、局部变量转移与嵌套 `block { ... }` 的直线函数，在
`KOVEN_OWNERSHIP_SHADOW_K02=1` 下运行 `kovenc check`，验证多错误数量/顺序/`prior_move`
标签与公开 `drops()` 清理计划零分歧。
"""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import random
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_ownership_k02_shadow as gate  # noqa: E402
from check_agent_pilot import matches_fields  # noqa: E402
from loan_kernel.kernel_differential import load_unique_json  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]

PRELUDE = """class Pure(val id: Int)
class Handle(val id: Int) { deinit() {} }
fun eatPure(own p: Pure): Unit {}
fun eatHandle(own h: Handle): Unit {}
fun lookPure(p: Pure): Unit {}
fun lookHandle(h: Handle): Unit {}
"""

HANDLE_ALL = ("a", "hx", "hy")
HANDLE_VARS = ("hx",)
PURE_ALL = ("b", "px", "py")
PURE_VARS = ("px",)


def k02_statement(rng: random.Random, depth: int) -> str:
    k = rng.randint(1, 99)
    tag = rng.randrange(10**6)
    h = rng.choice(HANDLE_ALL)
    p = rng.choice(PURE_ALL)
    hv = rng.choice(HANDLE_VARS)
    pv = rng.choice(PURE_VARS)
    simple = [
        f"eatHandle({h})",
        f"lookHandle({h})",
        f"eatPure({p})",
        f"lookPure({p})",
        f"{hv} = Handle({k})",
        f"{pv} = Pure({k})",
        f"val th{tag} = {h}",
        f"val tp{tag} = {p}",
        f"val nh{tag} = Handle({k})",
        f"val np{tag} = Pure({k})",
    ]
    if depth == 0 and rng.random() < 0.22:
        inner_stmts = [k02_statement(rng, 1) for _ in range(rng.randint(1, 3))]
        return "block { " + "; ".join(inner_stmts) + " }"
    return rng.choice(simple)


def program(seed: int) -> str:
    rng = random.Random(seed)
    body = "; ".join(k02_statement(rng, 0) for _ in range(rng.randint(3, 8)))
    function = (
        "fun f(own a: Handle, own b: Pure): Unit { "
        "var hx = Handle(1); val hy = Handle(2); "
        "var px = Pure(3); val py = Pure(4); "
        f"{body} }}"
    )
    return f"{PRELUDE}{function}\nfun main(): Unit {{}}\n"


def judge(cli: Path, name: str, root: Path, env: dict[str, str]):
    try:
        result = gate.run_one(cli, name, root, env, json_diagnostics=True)
    except (OSError, subprocess.TimeoutExpired, UnicodeError) as error:
        # One broken process must not discard the rest of the batch or its reproducers.
        return "failure", f"cannot complete K02 check: {error}"
    if gate.crashed(result):
        return "failure", f"kovenc crashed (exit {result.returncode})"
    if result.stdout:
        return "failure", "unexpected kovenc check stdout"
    if result.returncode not in gate.KNOWN_EXIT_CODES:
        return "failure", f"unexpected kovenc check exit {result.returncode}"
    try:
        report = gate.parse(result.stderr)
    except ValueError as error:
        return "failure", str(error)
    if result.returncode == gate.OPERATIONAL_FAILURE:
        return "failure", f"operational failure during K02 check: {result.stderr.strip()[-200:]}"
    if report is None or report.not_compared:
        return "failure", "no_report" if report is None else "not_compared"
    if report.divergences:
        return "failure", "; ".join(report.divergences)
    # Only f varies. The four fixed helpers agree, and only the empty main
    # lacks tracked locals. Counts alone cannot distinguish an excluded f.
    main_line = PRELUDE.count("\n") + 2
    if (report.functions != 6 or report.frontend_unsupported
            or report.out_of_scope_functions != [(f"{name}:{main_line}:1", "main")]
            or report.agree_diag != result.returncode
            or report.without_unit_drops != (4 if result.returncode else 0)):
        return "failure", f"missing or inconsistent target comparison (exit {result.returncode}): {report}"
    # The summary counts rejected functions, not individual errors. Bind
    # every formal error to the generated one-line body, never a helper.
    expected = {
        "schema": "koven.diagnostic", "version": 1, "severity": "error", "code": "L0131",
        "primary": {"source": name, "start": {"line": main_line - 1}},
    }
    errors = 0
    try:
        for line in result.stderr.splitlines():
            if line.startswith(gate.PREFIX):
                continue
            if not matches_fields(load_unique_json(line.encode()), expected):
                return "failure", f"unexpected diagnostic for f: {line}"
            errors += 1
    except ValueError as error:
        return "failure", f"invalid CLI diagnostic: {error}"
    if bool(errors) != bool(report.agree_diag):
        return "failure", "formal errors disagree with target comparison"
    return "report", report


def fuzz(cli: Path, seeds, jobs: int, keep: Path | None):
    stats, reasons, failures = Counter(), Counter(), []
    env = gate.k02_environment(dict(os.environ))
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        names = []
        for seed in seeds:
            name = f"k02_s{seed}.ko"
            (root / name).write_text(program(seed), encoding="utf-8")
            names.append(name)
        with ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
            outcomes = list(pool.map(lambda name: judge(cli, name, root, env), names))
        for name, (kind, value) in zip(names, outcomes):
            stats["programs"] += 1
            if kind == "failure":
                if value in ("no_report", "not_compared"):
                    stats[value] += 1
                failures.append(f"{name}: {value}")
                if keep is not None:
                    keep.mkdir(parents=True, exist_ok=True)
                    shutil.copy(root / name, keep / name)
            else:
                stats["target_rejected" if value.agree_diag else "target_accepted"] += 1
                stats["agree_diag"] += value.agree_diag
                stats["agree_cleanup"] += value.agree_cleanup
                stats["without_unit_drops"] += value.without_unit_drops
                stats["out_of_scope"] += value.out_of_scope
                stats["frontend_unsupported"] += value.frontend_unsupported
                reasons.update(value.out_of_scope_reasons)
    if not stats["programs"]:
        failures.append("k02 fuzz agreed on zero functions; generator or switch is broken")
    return stats, reasons, failures


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/debug/kovenc")
    parser.add_argument("--seed", type=int, default=0)
    parser.add_argument("--count", type=int, default=200)
    parser.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
    parser.add_argument("--keep", type=Path)
    parser.add_argument("--reasons", type=int, default=10)
    args = parser.parse_args()
    seeds = range(args.seed, args.seed + args.count)
    stats, reasons, failures = fuzz(args.cli.resolve(strict=True), seeds, args.jobs, args.keep)
    print(
        "ownership shadow k02 fuzz: "
        + " ".join(
            f"{k}={stats[k]}"
            for k in (
                "programs",
                "target_accepted",
                "target_rejected",
                "agree_diag",
                "agree_cleanup",
                "without_unit_drops",
                "out_of_scope",
                "frontend_unsupported",
                "not_compared",
                "no_report",
            )
        )
        + f" failures={len(failures)}"
    )
    for reason, count in reasons.most_common(args.reasons):
        print(f"  {count}\t{reason}")
    for failure in failures[:30]:
        print(f"FAIL {failure}")
    raise SystemExit(1 if failures else 0)
