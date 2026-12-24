#!/usr/bin/env python3
"""SPEC-1350：用 kovenc 编译运行随机组合程序，并与独立参考解释器逐字节比对。

明确的 UnsupportedNode / deferred 单独计为未实现；其余任何偏差都是缺陷并使命令失败。
"""
import argparse
import collections
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import platform
import re
import subprocess
import sys
import time

if __package__:
    from . import check_native_sanitizers as native, generated_lowering as ir
    from . import generated_lowering_cases as generator, generated_owner_checks as checks
else:
    import check_native_sanitizers as native
    import generated_lowering as ir
    import generated_lowering_cases as generator
    import generated_owner_checks as checks

Failure = checks.Failure
ROOT = Path(__file__).resolve().parents[1]
LIMITS = {"output_bytes": 1024 * 1024}
UNIMPLEMENTED = {
    "error: native build failed: native object UnsupportedSource: frontend lowering failed with UnsupportedNode":
        "UnsupportedNode",
    "error: native build failed: ownership analysis contains deferred codegen facts": "deferred",
}
# 释放后读取在默认分配器下常常仍得到旧值；填充已释放内存使它变成可见的输出差异。
RUN_ENV = ({"MallocScribble": "1", "MallocPreScribble": "1", "MallocLogFile": "/dev/null"}
           if platform.system() == "Darwin" else {"MALLOC_PERTURB_": "165"})


class Unimplemented(Exception):
    """编译器明确声明尚未接线；不是缺陷，也不算通过。"""


def build_failure(code, stderr):
    """把 kovenc build 的非零退出分类；只有精确的未实现文本才不算缺陷。"""
    lines = stderr.decode(errors="replace").strip().splitlines()
    if code == 2 and len(lines) == 1 and lines[0] in UNIMPLEMENTED:
        return Unimplemented(UNIMPLEMENTED[lines[0]])
    detail = "\n".join(lines)
    diagnostic = re.search(r"^error\[(L[0-9]+)\]", detail, re.M)
    if code == 1 and diagnostic:
        return Failure("frontend", "unexpected_frontend_rejection", diagnostic[1], detail)
    if code < 0 or code == 101:
        return Failure("build", "compiler_crash", f"exit {code}", detail)
    lowering = re.search(r"frontend lowering failed with (\w+)", detail)
    if lowering:
        return Failure("build", "lowering_error", lowering[1], detail)
    backend = re.search(r"native object (\w+)", detail)
    return Failure("build", "compiler_error", backend[1] if backend else f"exit {code}", detail)


def output_failure(expected, actual):
    """缩减需要不随源码删减改变的原因：按多出/缺少的析构或文本以及次序归类。"""
    before, after = expected.decode().splitlines(), actual.decode(errors="replace").splitlines()
    missing = collections.Counter(before) - collections.Counter(after)
    extra = collections.Counter(after) - collections.Counter(before)
    drops = lambda rows: any(row.startswith("drop ") for row in rows)
    if not missing and not extra:
        witness = "order"
    else:
        witness = ",".join(name for name, present in (
            ("missing-drop", drops(missing)), ("extra-drop", drops(extra)),
            ("text", any(not row.startswith("drop ") for row in [*missing, *extra]))) if present)
    first = next((index for index, pair in enumerate(zip(before, after)) if pair[0] != pair[1]),
                 min(len(before), len(after)))
    return Failure("native", "native_output_mismatch", witness,
                   f"line {first + 1}: expected {before[first:first + 3]!r}, actual {after[first:first + 3]!r}")


class Execution:
    def __init__(self, root, kovenc, timeout):
        self.root, self.kovenc, self.timeout = root, kovenc, timeout

    def run(self, command, directory, name, env=None):
        try:
            return native.run(command, directory, name, timeout=self.timeout, env=env, limits=LIMITS)
        except subprocess.TimeoutExpired as error:
            raise Failure(name, "timeout", "process-timeout", str(error)) from error
        except native.ResourceLimit as error:
            raise Failure(name, "resource_limit", "output-bytes", str(error)) from error

    def check(self, cases, name):
        """编译运行一组案例；成功返回 None，否则抛 Unimplemented 或 Failure。"""
        built = ir.program(cases)
        directory = self.root / name
        directory.mkdir(parents=True)
        (directory / "cases.json").write_text(json.dumps(cases, ensure_ascii=False) + "\n")
        self.check_source(built["source"], built["stdout"], name)

    def check_source(self, source, stdout, name):
        directory = self.root / name
        directory.mkdir(parents=True, exist_ok=True)
        (directory / "main.ko").write_text(source)
        (directory / "expected.stdout").write_text(stdout)
        executable = directory / "program"
        result = self.run([self.kovenc, "build", directory / "main.ko", "-o", executable], directory, "build")
        if result.returncode:
            raise build_failure(result.returncode, result.stderr)
        if result.stdout or result.stderr:
            raise Failure("build", "unexpected_output", "build-stream", result.stderr.decode(errors="replace"))
        try:
            ran = self.run([executable], directory, "run", RUN_ENV)
        finally:
            executable.unlink(missing_ok=True)
        if ran.returncode:
            raise Failure("native", "process_crash", f"exit {ran.returncode}", ran.stderr.decode(errors="replace"))
        expected = stdout.encode()
        if ran.stdout != expected:
            raise output_failure(expected, ran.stdout)
        if ran.stderr:
            raise Failure("native", "native_output_mismatch", "stderr", ran.stderr.decode(errors="replace"))


def verify(execution, cases, name):
    """返回每个案例的裁决；程序不通过时二分隔离，拆开后消失的缺陷记为组合缺陷。"""
    try:
        execution.check(cases, name)
        return [dict(case=case, status="pass") for case in cases]
    except (Unimplemented, Failure) as error:
        failure = error
    if len(cases) == 1:
        if isinstance(failure, Unimplemented):
            return [dict(case=cases[0], status="unimplemented", reason=str(failure))]
        return [dict(case=cases[0], status="defect", artifact=name, failure=failure)]
    middle = len(cases) // 2
    rows = verify(execution, cases[:middle], name + "a") + verify(execution, cases[middle:], name + "b")
    if all(row["status"] == "pass" for row in rows) or (
            isinstance(failure, Failure) and not any(row["status"] == "defect" for row in rows)):
        detail = failure if isinstance(failure, Failure) else Failure("build", "composition", str(failure))
        rows[0] = dict(case=cases[0], status="defect", artifact=name, failure=detail, composition=True)
    return rows


def recheck_known(execution):
    """已知缺陷必须原样复现；修复、改变原因或变成未实现都要求人工更新清单。"""
    changed = []
    for name, known in generator.KNOWN_DEFECTS.items():
        try:
            execution.check_source(known["source"], known["stdout"], f"known-{name}")
            observed = "pass"
        except Unimplemented as error:
            observed = f"unimplemented {error}"
        except Failure as failure:
            if failure.fingerprint == known["fingerprint"]:
                continue
            observed = "/".join(failure.fingerprint)
        changed.append(f"known defect {name} changed to {observed}; update KNOWN_DEFECTS")
    return changed


def minimize(execution, row, seconds):
    """同因结构化缩减，复用 SPEC-0269 的三次确认协议。"""
    def replay(case, attempt):
        try:
            execution.check([case], f"reduce-{row['case']['id']}/{attempt}")
        except Failure as failure:
            return failure
        except Unimplemented:
            pass
        return None
    return checks.minimize(row["case"], row["failure"], ir.shrink_candidates, replay,
                           lambda case: len(ir.program([case])["source"]), max_candidates=2000, seconds=seconds)


def summarize(rows, total, *, replay=False):
    """汇总计数并给出失败原因；案例丢失、缺陷或某能力族零通过都不能算绿。"""
    counts = collections.Counter(row["status"] for row in rows)
    passed = collections.Counter(feature for row in rows if row["status"] == "pass" for feature in row["case"]["features"])
    problems = []
    if len(rows) != total or len({row["case"]["id"] for row in rows}) != total:
        problems.append("case inventory mismatch")
    if counts["defect"]:
        problems.append(f"{counts['defect']} defect(s)")
    absent = [] if replay else [family for family in generator.FAMILIES
                                if not any(name.split(":")[0] == family or name == family for name in passed)]
    if absent:
        problems.append("no passing case for " + ", ".join(absent))
    return dict(total=total, passed=counts["pass"], unimplemented=counts["unimplemented"], defects=counts["defect"],
                unimplemented_reasons=dict(collections.Counter(
                    row["reason"] for row in rows if row["status"] == "unimplemented")),
                unimplemented_cases=[row["case"]["id"] for row in rows if row["status"] == "unimplemented"],
                passed_features=dict(sorted(passed.items())), problems=problems)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--artifacts", required=True, type=Path, help="尚不存在的证据目录")
    parser.add_argument("--kovenc", type=Path, default=ROOT / "target/debug/kovenc")
    parser.add_argument("--seed", type=int, default=1, help="起始种子")
    parser.add_argument("--seeds", type=int, default=1, help="连续种子个数")
    parser.add_argument("--cases", type=int, default=240, help="每个种子的案例数")
    parser.add_argument("--batch", type=int, default=6, help="每个程序合并的案例数")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--timeout", type=float, default=60, help="单个子进程秒数")
    parser.add_argument("--minimize-seconds", type=float, default=60, help="每种缺陷指纹的缩减预算，0 关闭")
    parser.add_argument("--replay", type=Path, help="重放证据目录中的 cases.json")
    args = parser.parse_args(argv)
    if args.seed < 0:
        # 种子会拼入函数名，负号不是合法标识符。
        parser.error("--seed must be non-negative")
    root = args.artifacts.resolve()
    root.mkdir(parents=True, exist_ok=False)
    started = time.monotonic()
    if args.replay:
        cases = json.loads(args.replay.read_text())
        batches = [cases]
    else:
        cases = [generator.generate(seed, index) for seed in range(args.seed, args.seed + args.seeds)
                 for index in range(args.cases)]
        batches = [cases[start:start + args.batch] for start in range(0, len(cases), args.batch)]
    execution = Execution(root, args.kovenc.resolve(), args.timeout)
    with ThreadPoolExecutor(args.jobs) as executor:
        rows = [row for group in executor.map(lambda item: verify(execution, item[1], f"p{item[0]:04d}"),
                                              enumerate(batches)) for row in group]
    report = summarize(rows, len(cases), replay=bool(args.replay))
    if not args.replay:
        report["known_defects"] = sorted(generator.KNOWN_DEFECTS)
        report["problems"] += recheck_known(execution)
    seen, defects = set(), []
    for row in rows:
        if row["status"] != "defect":
            continue
        failure = row["failure"]
        record = dict(id=row["case"]["id"], artifact=str(root / row["artifact"]), **failure.record())
        if args.minimize_seconds and not row.get("composition") and failure.fingerprint not in seen:
            seen.add(failure.fingerprint)
            reduced = minimize(execution, row, args.minimize_seconds)
            source = root / f"minimal-{row['case']['id']}.ko"
            source.write_text(ir.program([reduced["minimal"]])["source"])
            record.update(minimal=str(source), minimization=reduced["status"])
        defects.append(record)
    report.update(generator_version=generator.GENERATOR_VERSION, kovenc_sha256=checks.sha256(args.kovenc),
                  seeds=None if args.replay else [args.seed, args.seed + args.seeds - 1], defect_records=defects,
                  elapsed_seconds=round(time.monotonic() - started, 1))
    (root / "report.json").write_text(json.dumps(report, ensure_ascii=False, sort_keys=True, indent=2) + "\n")
    print(f"generated lowering: {report['passed']} passed, {report['unimplemented']} unimplemented, "
          f"{report['defects']} defects of {report['total']} in {report['elapsed_seconds']}s; "
          f"known defects: {', '.join(report.get('known_defects', [])) or 'not checked'}")
    for record in defects:
        print(f"  {record['id']}: {record['stage']}/{record['kind']}/{record['witness']} {record.get('minimal', record['artifact'])}")
    if report["problems"]:
        print(f"generated lowering failed: {'; '.join(report['problems'])}; artifacts: {root}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
