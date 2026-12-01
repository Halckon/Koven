"""对照中立输入与固定编译器的整值独占同步调用。

语料显式提供局部的可变性及已选实参模式。源码字节仅用于取得锚点。
运行 `python3 -m scripts.loan_kernel.ir1_exclusive_calls --compiler <kovenc>`。
"""

from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
import json
from pathlib import Path

from . import ir0_graph as graph
from . import ir1_ownership as ownership
from . import kernel_differential as tdv


CORPUS = tdv.CORPUS
CALL_LINE = 8


@dataclass(frozen=True)
class Fixture:
    mutability: str
    shared_root: str
    expected_code: str = ""
    expected_v1_code: str = ""
    parameter_modes: tuple[str, str] = ("inout", "borrow")


FIXTURES = {
    "exclusive-call-distinct-owner": Fixture("Var", "unrelated"),
    "exclusive-call-immutable-owner": Fixture("Val", "unrelated", "LOAN_IMMUTABLE", "L0134"),
    "exclusive-call-overlapping-owner": Fixture("Var", "original", "LOAN_CONFLICT", "L0135"),
}


def _span(source: Path, line: int, anchor: bytes, prefix: bytes = b"") -> graph.Span:
    location = tdv.source_span(source, line, anchor, prefix)
    if location is None:
        raise ValueError(f"{source.name}:{line}: 缺少唯一源码锚点 {prefix + anchor!r}")
    return graph.Span(location[1], location[2])


def build_fixture(source: Path, fixture: Fixture) -> graph.OwnershipGraph:
    """从独立提供的 Var/Val、形参模式和 owner 身份构图。"""
    original = graph.Place("original")
    shared = graph.Place(fixture.shared_root)
    first = _span(source, CALL_LINE, b"&original", b"inspect(")
    second = _span(source, CALL_LINE, fixture.shared_root.encode("ascii"), b", ")
    call = _span(source, CALL_LINE, f"inspect(&original, {fixture.shared_root})".encode("ascii"))
    return_span = _span(source, 9, b"return original")
    end = graph.Span(call.end - 1, call.end)
    kinds = {"inout": "Exclusive", "borrow": "Shared"}
    loans = tuple(
        graph.GraphStmt("LoanBegin", span, place=place, loan=loan, loan_kind=kinds[mode])
        for (place, span, loan), mode in zip(((original, first, "first"), (shared, second, "second")),
                                             fixture.parameter_modes)
    )
    entry = graph.BasicBlock("entry", (
        graph.GraphStmt("Init", _span(source, 6, b"Resource(1)"), place=original),
        graph.GraphStmt("Init", _span(source, 7, b"Resource(2)"), place=graph.Place("unrelated")),
        *loans,
    ), graph.GraphTerminator("Call", call, normal_bb="return"))
    after_call = graph.BasicBlock("return", (
        graph.GraphStmt("LoanEnd", end, loan="second"),
        graph.GraphStmt("LoanEnd", end, loan="first"),
        graph.GraphStmt("Move", _span(source, 9, b"original", b"return "), place=original),
    ), graph.GraphTerminator("Return", return_span))
    return graph.OwnershipGraph("transfer", "Ok", {
        "original": graph.LocalDecl("original", "Resource", mutability=fixture.mutability),
        "unrelated": graph.LocalDecl("unrelated", "Resource"),
    }, "entry", {entry.block_id: entry, after_call.block_id: after_call})


def _has_label(diagnostic: dict, source: Path, line: int, anchor: bytes, prefix: bytes) -> bool:
    labels = diagnostic.get("details", [])
    return isinstance(labels, list) and any(
        isinstance(label, dict) and label.get("kind") == "label"
        and tdv.matches_v1_location(label.get("location"), source, line, anchor, prefix)
        for label in labels
    )


def _matches_compiler(source: Path, fixture: Fixture, result: dict) -> bool:
    if not fixture.expected_v1_code:
        return result["verdict"] == "ACCEPT"
    if result["verdict"] != "REJECT":
        return False
    errors = [diagnostic for diagnostic in result["diagnostics"] if diagnostic["severity"] == "error"]
    if len(errors) != 1 or errors[0]["code"] != fixture.expected_v1_code:
        return False
    diagnostic = errors[0]
    if fixture.expected_v1_code == "L0134":
        return (
            tdv.matches_v1_location(diagnostic.get("primary"), source, CALL_LINE, b"&", b"inspect(")
            and _has_label(diagnostic, source, 6, b"original", b"val ")
        )
    return (
        tdv.matches_v1_location(diagnostic.get("primary"), source, CALL_LINE, b"original", b", ")
        and _has_label(diagnostic, source, CALL_LINE, b"&", b"inspect(")
    )


def _matches_graph(source: Path, fixture: Fixture, result: ownership.OwnershipResult) -> bool:
    if not fixture.expected_code:
        return result.verdict == "accept"
    if result.verdict != "reject":
        return False
    first = _span(source, CALL_LINE, b"&original", b"inspect(")
    if fixture.expected_code == "LOAN_IMMUTABLE":
        return result.diagnostics == (ownership.OwnershipDiagnostic("LOAN_IMMUTABLE", "original", first),)
    second = _span(source, CALL_LINE, b"original", b", ")
    return result.diagnostics == (ownership.OwnershipDiagnostic("LOAN_CONFLICT", "original", second, first),)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--compiler", type=Path, required=True)
    args = parser.parse_args(argv)
    compiler = args.compiler.resolve(strict=True)
    reports = []
    for case, fixture in FIXTURES.items():
        source = CORPUS / f"{case}.ko"
        v1 = tdv.v1_check(compiler, source, ownership_codes=("L0134", "L0135"))
        result = ownership.analyze(build_fixture(source, fixture))
        reports.append({
            "case": case, "input_sha256": tdv.sha256(source), "neutral_input": asdict(fixture),
            "fixed_compiler": v1, "graph": asdict(result),
            "matched": _matches_compiler(source, fixture, v1) and _matches_graph(source, fixture, result),
        })
    graph_sources = ("ir0_graph.py", "ir1_ownership.py", "ir1_exclusive_calls.py")
    print(json.dumps({
        "scope": "offline-neutral-exclusive-calls", "compiler_sha256": tdv.sha256(compiler),
        "graph_source_sha256": {name: tdv.sha256(Path(__file__).with_name(name)) for name in graph_sources},
        "reference_model": {"status": "not_applicable", "reason": "fixture requires explicit mutable root"},
        "cases": reports,
    }, ensure_ascii=True, indent=2))
    return 0 if all(report["matched"] for report in reports) else 1


if __name__ == "__main__":
    raise SystemExit(main())
