#!/usr/bin/env python3
"""SPEC-0976：所有权影子对照的随机差分。

按种子确定性地组合所有权形状（移动、共享与独占借用、字段与元素、借用局部、闭包捕获、分支与
循环）生成小函数，在 `KOVEN_OWNERSHIP_SHADOW=1` 下运行 `kovenc check`，汇总前端与内核的对照。
任何分歧、崩溃、约定外退出码或报告格式错误时失败，并把对应源码留在 `--keep` 目录供复现；
范围外按原因计数，用于决定下一步扩展哪种形状。报告解析与崩溃判定复用影子门禁脚本。
"""

import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import random
import shutil
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check_ownership_shadow as gate  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]

PRELUDE = """class Res(val n: Int)
class Holder(var a: Res, var n: Int)
class Outer(var inner: Holder)
value class Counter(var count: Int)
fun look(r: Res): Unit {}
fun lookb(r: Res): Boolean = true
fun eat(own r: Res): Unit {}
fun bump(inout r: Res): Unit {}
fun bumpc(inout ctr: Counter): Unit {}
fun bumpi(inout n: Int): Unit {}
fun lookh(h: Holder): Unit {}
fun view(r: Res): borrow Res from r = r
fun viewh(h: Holder): borrow Res from h = h.a
fun pair(a: Res, inout b: Res): Unit {}
fun run(f: () -> Unit): Unit { f() }
fun keep(own f: () -> Unit): Unit {}
fun withi(f: () -> Unit, inout r: Res): Unit { f() }
fun pick(c: Boolean): Boolean = c
"""

# 名称池：owned 形参、`var` 局部与 `val` 局部；容器、持有者、嵌套持有者、可空槽与 Copyable 跟踪槽各一个。
PARAMETERS = ("a", "b")
VAR_LOCALS = ("x",)
VAL_LOCALS = ("y",)
VALUES = PARAMETERS + VAR_LOCALS + VAL_LOCALS


def statement(rng, depth, borrows):
    """生成一条语句；`borrows` 是当前块内可用的借用局部名，按块复制以保持作用域。"""
    v, w = rng.choice(VALUES), rng.choice(VALUES)
    k = rng.randint(1, 9)
    tag = rng.randrange(10**6)
    simple = [
        f"eat({v})",
        f"look({v})",
        f"bump(&{v})",
        f"pair({v}, &{w})",
        f"{rng.choice(VAR_LOCALS)} = Res({k})",
        f"val t{tag} = {v}",
        "look(h.a)",
        "eat(h.a)",
        "bump(&h.a)",
        f"h.a = Res({k})",
        f"h.a = {v}",
        "lookh(h)",
        "look(o.inner.a)",
        f"o.inner.a = Res({k})",
        f"o.inner.a = {v}",
        f"xs.add({v})",
        "look(xs[0])",
        "bump(&xs[0])",
        f"xs[0] = Res({k})",
        "eat(xs.removeLast())",
        f"eat(opt ?: Res({k}))",
        f"look(opt ?: {v})",
        "eat(opt!!)",
        f"val sn{tag} = opt?.n ?: {k}",
        "if (opt != null) { look(opt) }",
        "bumpc(&ctr)",
        "bumpi(&ctr.count)",
        f"ctr.count = {k}",
        f"val cv{tag} = ctr.count",
        f"run({{ look({v}) }})",
        f"run({{ eat({v}) }})",
        f"keep({{ look({v}) }})",
        f"keep(move {{ eat({v}) }})",
        f"keep(move {{ look({v}) }})",
        f"withi({{ look({v}) }}, &{w})",
        "if (pick(c)) return",
    ]
    if borrows:
        name = rng.choice(borrows)
        simple += [f"look({name})", f"eat({name})", f"bump(&{name})"]
    if depth >= 2 or rng.random() < 0.7:
        if rng.random() < 0.15:
            name = f"l{len(borrows)}"
            source = rng.choice([f"view({v})", "viewh(h)", "xs[0]"])
            borrows.append(name)
            return f"borrow val {name} = {source}"
        return rng.choice(simple)
    shape = rng.randrange(6)
    if shape == 0:
        return f"if (pick(c)) {{ {block(rng, depth + 1, borrows)} }} else {{ {block(rng, depth + 1, borrows)} }}"
    if shape == 1:
        tail = "; break" if rng.random() < 0.5 else ""
        return f"while (pick(c)) {{ {block(rng, depth + 1, borrows)}{tail} }}"
    if shape == 2:
        return f"for (item in xs) {{ look(item); {block(rng, depth + 1, borrows)} }}"
    if shape == 3:
        return f"when {{ pick(c) -> {{ {block(rng, depth + 1, borrows)} }}; else -> {{ {block(rng, depth + 1, borrows)} }} }}"
    if shape == 4:
        op = rng.choice(("&&", "||"))
        return f"if (pick(c) {op} lookb({v})) {{ {block(rng, depth + 1, borrows)} }}"
    return f"run({{ {block(rng, depth + 1, borrows)} }})"


def block(rng, depth, borrows):
    inner = list(borrows)
    return "; ".join(statement(rng, depth, inner) for _ in range(rng.randint(1, 3)))


def program(seed):
    """种子决定的完整源码：前置声明、一个被测函数 `f` 与空 `main`。"""
    rng = random.Random(seed)
    body = block(rng, 0, []) + "; " + block(rng, 0, [])
    function = (
        "fun f(own a: Res, own b: Res, c: Boolean): Unit { "
        "var x = Res(10); val y = Res(11); var h = Holder(Res(12), 0); "
        "var o = Outer(Holder(Res(14), 1)); var opt: Res? = Res(15); "
        "var ctr = Counter(0); "
        f"var xs = mutableListOf(Res(13)); {body} }}"
    )
    return f"{PRELUDE}{function}\nfun main(): Unit {{}}\n"


def judge(cli, name, root, environment):
    """单个文件的结论：('report', Report) 或 ('failure', 描述)。"""
    result = gate.run_one(cli, name, root, environment)
    if gate.crashed(result):
        return "failure", f"kovenc crashed (exit {result.returncode})"
    if result.returncode not in gate.KNOWN_EXIT_CODES:
        return "failure", f"unexpected kovenc check exit {result.returncode}"
    try:
        report = gate.parse(result.stderr)
    except ValueError as error:
        return "failure", str(error)
    if result.returncode == gate.OPERATIONAL_FAILURE and (report is None or report.not_compared):
        return "failure", f"operational failure before the comparison: {result.stderr.strip()[-200:]}"
    if report is not None and report.divergences:
        return "failure", "; ".join(report.divergences)
    return "report", report


def fuzz(cli, seeds, jobs, keep):
    """返回 `(统计, 范围外原因计数, 失败列表)`；失败的源码复制到 `keep`。"""
    stats, reasons, failures = Counter(), Counter(), []
    environment = gate.shadow_environment(__import__("os").environ)
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        names = []
        for seed in seeds:
            name = f"s{seed}.ko"
            (root / name).write_text(program(seed))
            names.append(name)
        with ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
            outcomes = list(pool.map(lambda name: judge(cli, name, root, environment), names))
        for name, (kind, value) in zip(names, outcomes):
            stats["programs"] += 1
            if kind == "failure":
                failures.append(f"{name}: {value}")
                if keep is not None:
                    keep.mkdir(parents=True, exist_ok=True)
                    shutil.copy(root / name, keep / name)
            elif value is None:
                stats["no_report"] += 1
            elif value.not_compared:
                stats["not_compared"] += 1
            else:
                stats["agree"] += value.agree
                stats["out_of_scope"] += value.out_of_scope
                stats["frontend_unsupported"] += value.frontend_unsupported
                reasons.update(reason for _, reason in value.scoped)
                # 前置声明的函数总能对照；只有被测函数 `f` 本身进入对照才说明生成与开关有效。前置函数
                # 不含前端不支持的写法，前端不支持只来自 `f`（SPEC-1018）。
                if value.frontend_unsupported == 0 and all(
                    function != "f" for function, _ in value.scoped
                ):
                    stats["compared_f"] += 1
    return stats, reasons, failures


def verdict(stats, failures):
    """失败描述列表：逐程序失败，加上被测函数一个都没对照到时的整体失败。"""
    if stats["compared_f"] == 0:
        return failures + ["no generated function was compared; the generator or switch is broken"]
    return failures


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/debug/kovenc")
    parser.add_argument("--seed", type=int, default=0, help="first seed")
    parser.add_argument("--count", type=int, default=500)
    parser.add_argument("--jobs", type=int, default=__import__("os").cpu_count() or 1)
    parser.add_argument("--keep", type=Path, help="directory for failing sources")
    parser.add_argument("--reasons", type=int, default=10)
    arguments = parser.parse_args()
    seeds = range(arguments.seed, arguments.seed + arguments.count)
    stats, reasons, failures = fuzz(arguments.cli.resolve(strict=True), seeds, arguments.jobs,
                                    arguments.keep)
    failures = verdict(stats, failures)
    print("ownership shadow fuzz: " + " ".join(f"{key}={stats[key]}" for key in
          ("programs", "compared_f", "agree", "out_of_scope", "frontend_unsupported",
           "not_compared", "no_report")) +
          f" failures={len(failures)}")
    for reason, count in reasons.most_common(arguments.reasons):
        print(f"  {count}\t{reason}")
    for failure in failures:
        print(f"FAIL {failure}")
    raise SystemExit(1 if failures else 0)
