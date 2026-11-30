"""对照固定编译器与中立图的整值方法接收者两阶段借用。"""

from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
import json
from pathlib import Path

from . import ir0_graph as graph
from . import ir1_ownership as ownership
from . import kernel_differential as tdv


CORPUS = tdv.CORPUS
CALL_LINE = 10


@dataclass(frozen=True)
class Fixture:
    call: str
    argument_prefix: str
    argument_effect: str
    conflict: str = ""


FIXTURES = {
    "receiver-reservation-completed-read": Fixture("worker.update(worker.read())", "worker.update(", "nested-read"),
    "receiver-reservation-live-shared": Fixture(
        "worker.link(worker)", "worker.link(", "held-shared", "LOAN_ACTIVATION_CONFLICT",
    ),
    "receiver-reservation-move": Fixture("worker.update(consume(worker))", "consume(", "move", "LOAN_CONFLICT"),
}


def _span(source: Path, line: int, token: bytes, prefix: bytes = b"") -> graph.Span:
    located = tdv.source_span(source, line, token, prefix)
    if located is None:
        raise ValueError(f"{source.name}:{line}: 缺少唯一源码锚点 {prefix + token!r}")
    return graph.Span(located[1], located[2])


def build_fixture(source: Path, fixture: Fixture) -> graph.OwnershipGraph:
    """由语料显式给定实参效果与普通返回边，源码仅供应锚点。"""
    worker, output = graph.Place("worker"), graph.Place("output")
    receiver = _span(source, CALL_LINE, b"worker", b"    ")
    operand = _span(source, CALL_LINE, b"worker", fixture.argument_prefix.encode("ascii"))
    call = _span(source, CALL_LINE, fixture.call.encode("ascii"))
    argument_end = graph.Span(call.end - 1, call.end)
    ops = [
        graph.GraphStmt("Init", _span(source, 8, b"Counter(1)"), place=worker),
        graph.GraphStmt("Init", _span(source, 9, b"Counter(2)"), place=output),
        graph.GraphStmt("LoanBegin", receiver, "TwoPhaseReceiver", place=worker,
                        loan="receiver", loan_kind="Reserved"),
    ]
    activation = graph.GraphStmt("LoanActivate", argument_end, "TwoPhaseReceiver", loan="receiver")
    invoke = graph.GraphTerminator("Call", call, normal_bb="return")
    blocks = {}
    returning = []
    if fixture.argument_effect == "move":
        ops.append(graph.GraphStmt("Move", operand, place=worker))
        blocks["entry"] = graph.BasicBlock("entry", (*ops, activation), invoke)
    else:
        ops.append(graph.GraphStmt("LoanBegin", operand, place=worker, loan="argument", loan_kind="Shared"))
        if fixture.argument_effect == "nested-read":
            inner = _span(source, CALL_LINE, b"worker.read()")
            blocks["entry"] = graph.BasicBlock("entry", tuple(ops), graph.GraphTerminator(
                "Call", inner, normal_bb="activation",
            ))
            inner_end = graph.GraphStmt("LoanEnd", graph.Span(inner.end - 1, inner.end), loan="argument")
            blocks["activation"] = graph.BasicBlock("activation", (inner_end, activation), invoke)
        else:
            blocks["entry"] = graph.BasicBlock("entry", (*ops, activation), invoke)
            returning.append(graph.GraphStmt("LoanEnd", argument_end, loan="argument"))

    returning.extend((graph.GraphStmt("LoanEnd", argument_end, loan="receiver"), graph.GraphStmt(
        "Move", _span(source, 11, b"output", b"return "), place=output,
    )))
    blocks["return"] = graph.BasicBlock("return", tuple(returning), graph.GraphTerminator(
        "Return", _span(source, 11, b"return output"),
    ))
    return graph.OwnershipGraph("transfer", "Ok", {
        "worker": graph.LocalDecl("worker", "Counter", mutability="Var"),
        "output": graph.LocalDecl("output", "Counter"),
    }, "entry", blocks)


def _matches_compiler(source: Path, fixture: Fixture, result: dict) -> bool:
    if not fixture.conflict:
        return result["verdict"] == "ACCEPT"
    if result["verdict"] != "REJECT":
        return False
    errors = [d for d in result["diagnostics"] if d["severity"] == "error"]
    if len(errors) != 1 or errors[0]["code"] != "L0135":
        return False
    error = errors[0]
    labels = error.get("details", [])
    return (
        tdv.matches_v1_location(error.get("primary"), source, CALL_LINE, b"worker", fixture.argument_prefix.encode("ascii"))
        and isinstance(labels, list)
        and any(isinstance(d, dict) and d.get("kind") == "label" and tdv.matches_v1_location(
            d.get("location"), source, CALL_LINE, b"worker", b"    ",
        ) for d in labels)
    )


def matches_graph(source: Path, fixture: Fixture, result: ownership.OwnershipResult) -> bool:
    if not fixture.conflict:
        return result.verdict == "accept"
    return result.verdict == "reject" and result.diagnostics == (ownership.OwnershipDiagnostic(
        fixture.conflict, "worker", _span(source, CALL_LINE, b"worker", fixture.argument_prefix.encode("ascii")),
        _span(source, CALL_LINE, b"worker", b"    "),
    ),)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    args = parser.parse_args(argv)
    compiler = args.compiler.resolve(strict=True)
    cases = []
    for name, fixture in FIXTURES.items():
        source = CORPUS / f"{name}.ko"
        v1 = tdv.v1_check(compiler, source)
        result = ownership.analyze(build_fixture(source, fixture))
        cases.append({
            "case": name, "input_sha256": tdv.sha256(source), "neutral_input": asdict(fixture),
            "fixed_compiler": v1, "graph": asdict(result),
            "matched": _matches_compiler(source, fixture, v1) and matches_graph(source, fixture, result),
        })
    print(json.dumps({
        "scope": "offline-neutral-receiver-reservation", "compiler_sha256": tdv.sha256(compiler),
        "reference_model": {"status": "not_applicable", "reason": "separately authored typed receiver inputs"},
        "cases": cases,
    }, ensure_ascii=True, indent=2))
    return 0 if all(case["matched"] for case in cases) else 1


if __name__ == "__main__":
    raise SystemExit(main())
