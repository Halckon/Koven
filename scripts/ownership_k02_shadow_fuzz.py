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
from dataclasses import dataclass
from itertools import product
import os
from pathlib import Path
import random
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_ownership_k02_shadow as gate  # noqa: E402
from check_ownership_k02_entries import moved_value  # noqa: E402
from check_agent_pilot import location, matches_fields  # noqa: E402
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


@dataclass(frozen=True)
class Step:
    text: str
    root: str = ""
    action: str = ""
    formal_line: int = 0
    target: str = ""


def k02_statement(rng: random.Random, depth: int) -> list[Step]:
    k = rng.randint(1, 99)
    tag = rng.randrange(10**6)
    h = rng.choice(HANDLE_ALL)
    p = rng.choice(PURE_ALL)
    hv = rng.choice(HANDLE_VARS)
    pv = rng.choice(PURE_VARS)
    simple = [
        Step(f"eatHandle({h})", h, "move", 4),
        Step(f"lookHandle({h})", h, "read", 6),
        Step(f"eatPure({p})", p, "move", 3),
        Step(f"lookPure({p})", p, "read", 5),
        Step(f"{hv} = Handle({k})", hv, "reset"),
        Step(f"{pv} = Pure({k})", pv, "reset"),
        Step(f"val th{tag} = {h}", h, "move"),
        Step(f"val tp{tag} = {p}", p, "move"),
        Step(f"val nh{tag} = Handle({k})"),
        Step(f"val np{tag} = Pure({k})"),
    ]
    if depth == 0 and rng.random() < 0.22:
        return [Step("block { "), *statements(rng, 1, rng.randint(1, 3)), Step(" }")]
    return [rng.choice(simple)]


def statements(rng, depth, count):
    for i in range(count):
        if i:
            yield Step("; ")
        yield from k02_statement(rng, depth)


def sample(seed: int, name: str):
    rng = random.Random(seed)
    return render(name, statements(rng, 0, rng.randint(3, 8)))


def render(name, steps):
    line = ("fun f(own a: Handle, own b: Pure): Unit { "
            "var hx = Handle(1); val hy = Handle(2); "
            "var px = Pure(3); val py = Pure(4); ")
    moved, errors = {}, []
    for step in steps:
        line += step.text
        if step.action == "reset":
            moved.pop(step.root, None)
        elif step.root:
            # Uses are the last identifier of the generated operation. Earlier
            # errors do not consume a second value or replace the original move.
            pos = line.rindex(step.root)
            if step.root in moved:
                errors.append((pos, moved[step.root], step.root, step.formal_line))
            elif step.action == "move":
                moved[step.root] = pos
                # 仅成功的整根写入重建已有目标。新名字初次出现时没有移出历史。
                if step.target:
                    moved.pop(step.target, None)

    text = f"{PRELUDE}{line} }}\nfun main(): Unit {{}}\n"
    body_line = PRELUDE.count("\n") + 1

    def at(number, prefix, spelling):
        return {**location(Path(name), text, number, prefix, spelling), "source": name}

    def parameter(number):
        if not number:
            return None
        prefix, tail = PRELUDE.splitlines()[number - 1].split("(", 1)
        return at(number, prefix + "(", tail.split(")", 1)[0])

    expected = [moved_value(at(body_line, line[:pos], root),
                            at(body_line, line[:origin], root), parameter(formal))
                for pos, origin, root, formal in errors]
    return text, expected


def transfer_cases():
    """Cross binding recovery with live and moved assignment destinations."""
    types = (("Handle", "a", "hx", "hy", 4, 6), ("Pure", "b", "px", "py", 3, 5))
    flags = (False, True)
    for spec, nested, moved, state, retry in product(types, flags, flags, ("new", "live", "empty"), flags):
        kind, src, slot, refill, eat_line, look_line = spec
        target = "tmp" if state == "new" else slot

        def eat(root):
            return Step(f"eat{kind}({root})", root, "move", eat_line)

        def look(root):
            return Step(f"look{kind}({root})", root, "read", look_line)

        ops = []
        if moved:
            ops.append(eat(src))
        if state == "empty":
            ops.append(eat(slot))
        lhs = "var tmp" if state == "new" else slot
        ops.extend([Step(f"{lhs} = {src}", src, "move", target=target), look(target), eat(target)])
        if retry:
            ops.extend([eat(target), look(src)])
        ops.extend([Step(f"{target} = {refill}", refill, "move", target=target),
                    look(target), eat(target)])

        steps = [Step("block { ")] if nested else []
        for i, op in enumerate(ops):
            if i:
                steps.append(Step("; "))
            steps.append(op)
        if nested:
            steps.append(Step(" }"))
        name = f"k02_{kind}_{state}_block{int(nested)}_moved{int(moved)}_retry{int(retry)}.ko"
        yield name, *render(name, steps)


def program(seed: int) -> str:
    return sample(seed, f"k02_s{seed}.ko")[0]


def judge(cli: Path, name: str, root: Path, env: dict[str, str], expected):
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
    try:
        errors = [load_unique_json(line.encode()) for line in result.stderr.splitlines()
                  if not line.startswith(gate.PREFIX)]
    except ValueError as error:
        return "failure", f"invalid CLI diagnostic: {error}"
    if bool(expected) != bool(report.agree_diag) or len(errors) != len(expected):
        return "failure", (f"expected {len(expected)} diagnostics, got {len(errors)} "
                           f"with {report.agree_diag} rejected functions")
    for index, (actual, wanted) in enumerate(zip(errors, expected)):
        if not matches_fields(actual, wanted):
            return "failure", f"diagnostic {index} differs at expected byte {wanted['primary']['byte_start']}"
    return "report", report


def fuzz(cli: Path, seeds, jobs: int, keep: Path | None):
    def random_cases():
        for seed in seeds:
            name = f"k02_s{seed}.ko"
            yield name, *sample(seed, name)

    return run_cases(cli, random_cases(), jobs, keep)


def run_cases(cli: Path, programs, jobs: int, keep: Path | None):
    stats, reasons, failures = Counter(), Counter(), []
    env = gate.k02_environment(dict(os.environ))
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        cases = []
        for name, source, expected in programs:
            (root / name).write_text(source, encoding="utf-8")
            cases.append((name, expected))
        with ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
            outcomes = list(pool.map(lambda case: judge(cli, case[0], root, env, case[1]), cases))
        for (name, _), (kind, value) in zip(cases, outcomes):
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
    parser.add_argument("--transfers", action="store_true", help="运行固定的整根转移与恢复矩阵")
    parser.add_argument("--seed", type=int, help="首个随机种子，默认 0")
    parser.add_argument("--count", type=int, help="随机程序数，默认 200")
    parser.add_argument("--jobs", type=int, default=os.cpu_count() or 1)
    parser.add_argument("--keep", type=Path)
    parser.add_argument("--reasons", type=int, default=10)
    args = parser.parse_args()
    if args.transfers and (args.seed is not None or args.count is not None):
        parser.error("--transfers 不能与 --seed 或 --count 同用")
    cli = args.cli.resolve(strict=True)
    if args.transfers:
        stats, reasons, failures = run_cases(cli, transfer_cases(), args.jobs, args.keep)
    else:
        start = args.seed or 0
        count = 200 if args.count is None else args.count
        stats, reasons, failures = fuzz(cli, range(start, start + count), args.jobs, args.keep)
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
