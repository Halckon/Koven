"""验证直接单来源借用返回与调用方正常边，源码字节只提供诊断锚点。"""

from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
import json
from pathlib import Path

from . import ir0_graph as graph
from . import ir1_ownership as ownership
from . import kernel_differential as tdv


CORPUS = tdv.CORPUS


@dataclass(frozen=True)
class Fixture:
    returned_from: str
    move_while_live: str = ""
    move_after_use: str = ""
    rejection: str = ""
    branched: bool = False


FIXTURES = {
    "borrow-return-ends-after-use": Fixture("source", "other", "source"),
    "borrow-return-live-source": Fixture("source", "source", rejection="L0135"),
    "borrow-return-wrong-origin": Fixture("second", rejection="L0162"),
    "borrow-return-branch-same-source": Fixture("source", branched=True),
    "borrow-return-branch-wrong-source": Fixture("second", rejection="L0162", branched=True),
}


def _span(source: Path, line: int, anchor: bytes, prefix: bytes = b"") -> graph.Span:
    location = tdv.source_span(source, line, anchor, prefix)
    if location is None:
        raise ValueError(f"{source.name}:{line}: 缺少唯一源码锚点 {prefix + anchor!r}")
    return graph.Span(location[1], location[2])


def build_callee(source: Path, fixture: Fixture) -> graph.OwnershipGraph:
    contract = graph.BorrowReturn("source", _span(source, 3, b"source", b"borrow "))
    returned = graph.Place(fixture.returned_from, ("name",))
    expression = f"{returned.root}.name".encode("ascii")
    if fixture.branched:
        condition = _span(source, 4, b"flag", b"if (")
        early = _span(source, 4, b"source.name", b"return ")
        final = _span(source, 5, expression, b"return ")
        blocks = {
            "entry": graph.BasicBlock("entry", (), graph.GraphTerminator("Branch", condition, targets=("early", "final"))),
            "early": graph.BasicBlock("early", (), graph.GraphTerminator(
                "Return", early, return_place=graph.Place("source", ("name",)),
            )),
            "final": graph.BasicBlock("final", (), graph.GraphTerminator("Return", final, return_place=returned)),
        }
    else:
        span = _span(source, 3, expression, b"= ")
        blocks = {"entry": graph.BasicBlock("entry", (), graph.GraphTerminator("Return", span, return_place=returned))}
    locals_by_name = {name: graph.LocalDecl(name, "Holder", mode="Borrow") for name in ("source", "second")}
    return graph.OwnershipGraph("nameOf", "Ok", locals_by_name, "entry", blocks, contract)


def build_caller(source: Path, fixture: Fixture, callee: graph.OwnershipGraph, *,
                 actuals: tuple[str, str] = ("source", "other")) -> graph.OwnershipGraph:
    """给已通过来源检查的直接返回重定位，保留选中的实参 loan。"""
    returned = callee.blocks[callee.entry].terminator.return_place
    first, second = actuals
    call = _span(source, 9, f"nameOf({first}, {second})".encode())
    close = graph.Span(call.end - 1, call.end)
    first_arg = _span(source, 9, first.encode(), b"nameOf(")
    second_arg = _span(source, 9, second.encode(), f"nameOf({first}, ".encode())
    # loan 身份由形参位置决定；实参即使绑定同一局部也有两份调用期 loan。
    args = {"source": ("source_arg", graph.Place(first)), "second": ("other_arg", graph.Place(second))}
    source_loan, root = args[callee.borrow_return.source]
    (unrelated_loan,) = set(loan for loan, _ in args.values()) - {source_loan}
    result = graph.CallBorrow("result", callee.borrow_return.source,
                              tuple((param, loan) for param, (loan, _) in args.items()), returned.projections)
    entry = graph.BasicBlock("entry", (
        graph.GraphStmt("Init", _span(source, 7, b'Holder("borrowed")'), place=graph.Place("source")),
        graph.GraphStmt("Init", _span(source, 8, b'Holder("other")'), place=graph.Place("other")),
        graph.GraphStmt("LoanBegin", first_arg, place=args["source"][1], loan="source_arg", loan_kind="Shared"),
        graph.GraphStmt("LoanBegin", second_arg, place=args["second"][1], loan="other_arg", loan_kind="Shared"),
    ), graph.GraphTerminator("Call", call, normal_bb="normal", borrow_result=result))
    after = [
        graph.GraphStmt("LoanBegin", close, place=graph.Place(root.root, returned.projections),
                        loan="result", loan_kind="Shared", parent_loan=source_loan),
        graph.GraphStmt("LoanEnd", close, loan=unrelated_loan),
        graph.GraphStmt("Move", _span(source, 10, fixture.move_while_live.encode("ascii"), b"consume("),
                        place=graph.Place(fixture.move_while_live)),
        graph.GraphStmt("LoanUse", _span(source, 11, b"view", b"println("), loan="result"),
        graph.GraphStmt("LoanEnd", _span(source, 11, b")", b"println(view"), loan="result"),
        graph.GraphStmt("LoanEnd", _span(source, 11, b")", b"println(view"), loan=source_loan),
    ]
    if fixture.move_after_use:
        after.append(graph.GraphStmt("Move", _span(source, 12, fixture.move_after_use.encode("ascii"), b"consume("),
                                     place=graph.Place(fixture.move_after_use)))
    exit_span = _span(source, 13 if fixture.move_after_use else 12, b"}")
    normal = graph.BasicBlock("normal", tuple(after), graph.GraphTerminator("Return", exit_span))
    locals_by_name = {name: graph.LocalDecl(name, "Holder") for name in ("source", "other")}
    return graph.OwnershipGraph("main", "Ok", locals_by_name, "entry", {"entry": entry, "normal": normal})


def analyze_fixture(source: Path, fixture: Fixture) -> ownership.OwnershipResult:
    callee = build_callee(source, fixture)
    result = ownership.analyze(callee)
    if result.verdict != "accept" or not fixture.move_while_live:
        return result
    return ownership.analyze(build_caller(source, fixture, callee))


def _diagnostic_expectation(fixture: Fixture):
    if fixture.rejection == "L0162":
        primary = (5, b"second.name", b"return ") if fixture.branched else (3, b"second.name", b"= ")
        return "RETURN_ORIGIN_MISMATCH", "second", primary, (3, b"source", b"borrow ")
    return "LOAN_CONFLICT", "source", (10, b"source", b"consume("), (9, b"source", b"nameOf(")


def matches_graph(source: Path, fixture: Fixture, result: ownership.OwnershipResult) -> bool:
    if not fixture.rejection:
        return result.verdict == "accept"
    code, local, primary, related = _diagnostic_expectation(fixture)
    return result.verdict == "reject" and result.diagnostics == (
        ownership.OwnershipDiagnostic(code, local, _span(source, *primary), _span(source, *related)),
    )


def _matches_compiler(source: Path, fixture: Fixture, result: dict) -> bool:
    if not fixture.rejection:
        return result["verdict"] == "ACCEPT"
    if result["verdict"] != "REJECT":
        return False
    errors = [d for d in result["diagnostics"] if d["severity"] == "error"]
    if len(errors) != 1 or errors[0]["code"] != fixture.rejection:
        return False
    _, _, primary, related = _diagnostic_expectation(fixture)
    labels = errors[0].get("details", [])
    return (
        tdv.matches_v1_location(errors[0].get("primary"), source, *primary)
        and isinstance(labels, list)
        and any(isinstance(label, dict) and label.get("kind") == "label"
                and tdv.matches_v1_location(label.get("location"), source, *related) for label in labels)
    )


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    compiler = parser.parse_args(argv).compiler.resolve(strict=True)
    cases = []
    for name, fixture in FIXTURES.items():
        source = CORPUS / f"{name}.ko"
        v1 = tdv.v1_check(compiler, source, ownership_codes=("L0135", "L0162"))
        result = analyze_fixture(source, fixture)
        cases.append({
            "case": name, "input_sha256": tdv.sha256(source), "neutral_input": asdict(fixture),
            "fixed_compiler": v1, "graph": asdict(result),
            "matched": _matches_compiler(source, fixture, v1) and matches_graph(source, fixture, result),
        })
    graph_sources = ("ir0_graph.py", "ir1_ownership.py", "ir1_borrow_returns.py")
    print(json.dumps({
        "scope": "offline-neutral-borrow-return", "compiler_sha256": tdv.sha256(compiler),
        "graph_source_sha256": {name: tdv.sha256(Path(__file__).with_name(name)) for name in graph_sources},
        "reference_model": {"status": "not_applicable", "reason": "separately authored direct return inputs"},
        "cases": cases,
    }, ensure_ascii=False, indent=2))
    return 0 if all(case["matched"] for case in cases) else 1


if __name__ == "__main__":
    raise SystemExit(main())
