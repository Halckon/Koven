"""对照普通返回借用在四个 caller 分支中的显式终点与固定编译器静态判定。

保守语料以外层作用域出口为终点。中立图验证给定终点的可用性，不推导跨臂 last-use。
"""

from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
from functools import partial
import json
from pathlib import Path
from tempfile import TemporaryDirectory

from . import caller_rust_replay
from . import ir0_graph as graph
from . import ir1_ownership as ownership
from . import kernel_differential as diff
from .ir1_borrow_returns import _span
from .ir1_exclusive_calls import _has_label
from .ir1_shared_conflict_witness import matches_native_conflict


Events = tuple[tuple[str, int], ...]


@dataclass(frozen=True)
class Fixture:
    call_in_then: bool
    then_events: Events
    else_events: Events
    join_events: Events
    return_line: int


# 行号用于取源锚。End 依次归还结果 loan 和选定实参 loan。
CASES = {
    "arm-local": Fixture(True, (("Use", 11), ("End", 12)), (("Move", 13),), (), 15),
    "other-arm-move": Fixture(False, (("Use", 11),), (("Move", 13),), (("End", 15),), 15),
    "both-use-before-move": Fixture(False, (("Use", 11),), (("Use", 13),), (("Move", 15), ("End", 16)), 16),
    "join-use-after-move": Fixture(False, (("Move", 11),), (("Use", 13),), (("Use", 15), ("End", 16)), 16),
}


def build_graph(case: str, source: Path) -> graph.OwnershipGraph:
    """用独立的调用来源、控制流和结束边构图。"""
    fixture = CASES[case]
    span = partial(_span, source)
    root, other = graph.Place("source"), graph.Place("other")
    call_line, branch_line = (10, 9) if fixture.call_in_then else (9, 10)
    call_span = span(call_line, b"nameOf(source, other)")
    close = graph.Span(call_span.end - 1, call_span.end)
    initial = (
        graph.GraphStmt("Init", span(7, b'Holder("borrowed")'), place=root),
        graph.GraphStmt("Init", span(8, b'Holder("other")'), place=other),
    )
    operands = (
        graph.GraphStmt("LoanBegin", span(call_line, b"source", b"nameOf("), place=root,
                        loan="source_arg", loan_kind="Shared"),
        graph.GraphStmt("LoanBegin", span(call_line, b"other", b"source, "), place=other,
                        loan="other_arg", loan_kind="Shared"),
    )
    # 宿主给定 nameOf 两个形参的实参身份，以及从 source 返回的字段。
    returned = graph.CallBorrow("result", "source", (("source", "source_arg"), ("second", "other_arg")), ("name",))
    call = graph.GraphTerminator("Call", call_span, normal_bb="normal", borrow_result=returned)
    normal = (
        graph.GraphStmt("LoanBegin", close, place=graph.Place(root.root, returned.projections),
                        loan="result", loan_kind="Shared", parent_loan="source_arg"),
        graph.GraphStmt("LoanEnd", close, loan="other_arg"),
    )
    branch = graph.GraphTerminator("Branch", span(branch_line, b"flag", b"if ("), targets=("then", "else"))
    left_exit = graph.GraphTerminator("Goto", span(12, b"}"), target="join")
    right_exit = graph.GraphTerminator("Goto", span(14, b"}"), target="join")

    def statements(events: Events):
        for kind, line in events:
            if kind == "Use":
                yield graph.GraphStmt("LoanUse", span(line, b"view", b"println("), loan="result")
            elif kind == "Move":
                yield graph.GraphStmt("Move", span(line, b"source", b"consume("), place=root)
            elif kind == "End":
                end = span(line, b"}")
                yield graph.GraphStmt("LoanEnd", end, loan="result")
                yield graph.GraphStmt("LoanEnd", end, loan="source_arg")
            else:
                raise ValueError(f"未知中立事件 {kind}")

    then = tuple(statements(fixture.then_events))
    if fixture.call_in_then:
        blocks = {
            "entry": graph.BasicBlock("entry", initial, branch),
            "then": graph.BasicBlock("then", operands, call),
            "normal": graph.BasicBlock("normal", normal + then, left_exit),
        }
    else:
        blocks = {
            "entry": graph.BasicBlock("entry", initial + operands, call),
            "normal": graph.BasicBlock("normal", normal, branch),
            "then": graph.BasicBlock("then", then, left_exit),
        }
    blocks["else"] = graph.BasicBlock("else", tuple(statements(fixture.else_events)), right_exit)
    ret = graph.GraphTerminator("Return", span(fixture.return_line, b"}"))
    blocks["join"] = graph.BasicBlock("join", tuple(statements(fixture.join_events)), ret)
    locals_by_name = {name: graph.LocalDecl(name, "Holder") for name in ("source", "other")}
    return graph.OwnershipGraph("probe", "Ok", locals_by_name, "entry", blocks)


# 预期诊断独立于中立事件。三个反例的主范围分别位于互斥臂、合流后、合流前。
_MOVE_LINES = {"other-arm-move": 13, "both-use-before-move": 15, "join-use-after-move": 11}


def matches(case, source, analyzed, native, *, require_roles=False):
    if case == "arm-local":
        return analyzed.verdict == "accept" and native["verdict"] == "ACCEPT"
    primary = (_MOVE_LINES[case], b"source", b"consume(")
    related = (9, b"source", b"nameOf(")
    expected = ownership.OwnershipDiagnostic("LOAN_CONFLICT", "source", _span(source, *primary), _span(source, *related))
    if analyzed.verdict != "reject" or analyzed.diagnostics != (expected,) or native["verdict"] != "REJECT":
        return False
    formal = (2, b"own h: Holder", b"consume(")
    if require_roles:
        return matches_native_conflict(native, source, primary, related, formal)
    errors = [item for item in native["diagnostics"] if item["severity"] == "error"]
    return (len(errors) == 1 and errors[0]["code"] == "L0135"
            and diff.matches_v1_location(errors[0].get("primary"), source, *primary)
            and _has_label(errors[0], source, *related)
            and _has_label(errors[0], source, *formal))


def matches_rust(case, source, row):
    """核对两条路径及每个 owner。整程序的接受或拒绝无法区分路径交换或遗漏。"""
    if row["status"] != "OK":
        return False
    fixture = CASES[case]
    span = partial(_span, source)

    def accepted(end):
        return {"kind": "borrow", "local": 0, "field": 0, "verdict": "ACCEPT", "end": end}

    if fixture.call_in_then:
        return (row["then"] == [accepted(span(11, b"println(view)").end)] and row["else"] == [
            {"kind": "owner", "local": 0, "verdict": "TRANSFERRED"},
            {"kind": "owner", "local": 1, "verdict": "RETAINED"},
        ])

    def interval(line, anchor, prefix):
        loc = span(line, anchor, prefix)
        return [loc.start, loc.end]

    conflict = {"kind": "borrow", "local": 0, "verdict": "REJECT", "code": "L0135",
                "primary": interval(_MOVE_LINES[case], b"source", b"consume("),
                "origin": interval(9, b"source", b"nameOf("),
                "parameter": interval(2, b"own h: Holder", b"consume(")}
    live = accepted(span(fixture.return_line, b"}").end)
    # 三份外层绑定原例固定了冲突所在的路径。双方经过共同消费时两臂均须有证据。
    rejected_arms = {"other-arm-move": ("else",), "both-use-before-move": ("then", "else"),
                     "join-use-after-move": ("then",)}
    return all(row[arm] == [conflict if arm in rejected_arms[case] else live] for arm in ("then", "else"))


def complete_native(native):
    if native["verdict"] != "REJECT":
        return native["verdict"] == "ACCEPT"

    def has_evidence(item, key):
        message = item.get("message")
        return isinstance(message, str) and bool(message.strip()) and diff.has_v1_location(item.get(key))

    errors = [item for item in native["diagnostics"] if item["severity"] == "error"]
    for error in errors:
        details = error.get("details")
        if not has_evidence(error, "primary") or not isinstance(details, list):
            return False
        labels = [item for item in details if isinstance(item, dict) and item.get("kind") == "label"]
        if len(labels) < 2 or not all(has_evidence(item, "location") for item in labels):
            return False
    return bool(errors)


def complete_rust(fixture, row):
    if row["status"] != "OK":
        return False
    # 臂内借用的另一臂须交代两个根。两臂互换仍有完整观测，由 matches_rust 判差异。
    if fixture.call_in_then:
        return sum(item["kind"] == "owner" for arm in ("then", "else") for item in row[arm]) >= 2
    return True


def compare(compiler, sources, rust_replay):
    report = {"scope": "offline-caller-branch-lifetimes", "compiler_sha256": diff.sha256(compiler), "cases": []}
    incomplete = False
    if rust_replay:
        status, rows = caller_rust_replay.run(sources)
        report["rust_replay"] = {"status": status}
        incomplete = status != "OK"
    for index, ((case, fixture), source) in enumerate(zip(CASES.items(), sources)):
        analyzed = ownership.analyze(build_graph(case, source))
        native = diff.v1_check(compiler, source, ownership_codes=("L0135",))
        agreed = matches(case, source, analyzed, native, require_roles=rust_replay)
        result = {"case": case, "input_sha256": diff.sha256(source), "neutral_input": asdict(fixture),
                  "graph": asdict(analyzed), "fixed_compiler": native, "matched": agreed}
        if rust_replay:
            row = rows[index] if status == "OK" else {"status": status}
            result["rust"] = row
            if (analyzed.verdict not in ("accept", "reject") or not complete_native(native)
                    or not complete_rust(fixture, row)):
                incomplete = True
                result["incomplete"] = True
                result["matched"] = False
            else:
                result["matched"] = agreed and matches_rust(case, source, row)
        report["cases"].append(result)
    if incomplete:
        return report, 2
    return report, int(not all(row["matched"] for row in report["cases"]))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--rust-replay", action="store_true", help="同时核对 Rust Phase 2 宿主在 then/else 的完整结果")
    args = parser.parse_args(argv)
    try:
        compiler = args.compiler.resolve(strict=True)
        sources = [diff.CORPUS / f"caller-{case}.ko" for case in CASES]
        if args.rust_replay:
            with TemporaryDirectory() as tmp:
                snapshots = []
                for source in sources:
                    snapshot = Path(tmp) / source.stem / source.name
                    snapshot.parent.mkdir()
                    snapshot.write_bytes(source.read_bytes())
                    snapshots.append(snapshot)
                report, code = compare(compiler, snapshots, True)
        else:
            report, code = compare(compiler, sources, False)
    except (OSError, ValueError) as error:
        report, code = {"scope": "offline-caller-branch-lifetimes", "status": "INPUT_ERROR", "reason": str(error)}, 2
    print(json.dumps(report, ensure_ascii=False, indent=2))
    return code


if __name__ == "__main__":
    raise SystemExit(main())
