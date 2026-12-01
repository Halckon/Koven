"""比较一级字段同步重借的离线图与固定编译器的三个诊断位置。"""

from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
import json
from pathlib import Path

from . import ir0_graph as graph
from . import ir1_ownership as ownership
from . import kernel_differential as diff
from .ir1_borrow_returns import _span


@dataclass(frozen=True)
class Fixture:
    parent_kind: str
    right_mutability: str
    write_field: str
    expected_code: str = ""


FIXTURES = {
    "distinct-fields": Fixture("Exclusive", "Var", "right"),
    "same-field": Fixture("Exclusive", "Var", "left", "L0135"),
    "shared-parent": Fixture("Shared", "Var", "right", "L0134"),
    "val-field": Fixture("Exclusive", "Val", "right", "L0134"),
}
FIRST_ARGUMENT = (3, b"held.left", b"visit(")
WRITE = (3, b"&", b", ")
PARAMETER = (2, b"inout target: String", b"borrow seen: String, ")


def build_fixture(source: Path, fixture: Fixture) -> graph.OwnershipGraph:
    """用手工提供的字段身份、声明可变性和父权限构图。held 指向调用方持有的同一整值。"""
    field = fixture.write_field
    right_mode = fixture.right_mutability.lower().encode()
    declaration = b"class Holder(var left: String, " + right_mode + b" right: String)"
    lines = source.read_bytes().splitlines()
    if not lines or lines[0] != declaration:
        raise ValueError(f"{source.name}: 需要已固定的普通 Holder class 字段声明")
    _span(source, 2, b"fun visit(borrow seen: String, inout target: String): Unit")
    parent_mode = b"inout " if fixture.parent_kind == "Exclusive" else b"borrow "
    _span(source, 3, b"fun relay(" + parent_mode + b"held: Holder): Unit")
    parent = _span(source, 3, b"held", parent_mode)
    root = graph.Place("held")
    call = _span(source, 3, f"visit(held.left, &held.{field})".encode())
    end = graph.Span(call.end - 1, call.end)
    entry = graph.BasicBlock("entry", (
        graph.GraphStmt("Init", _span(source, 4, b'Holder("a", "b")'), place=root),
        graph.GraphStmt("LoanBegin", parent, place=root, loan="parent", loan_kind=fixture.parent_kind),
        graph.GraphStmt("LoanBegin", _span(source, *FIRST_ARGUMENT), place=graph.Place("held", ("left",)),
                        loan="read", loan_kind="Shared", parent_loan="parent"),
        graph.GraphStmt("LoanBegin", _span(source, *WRITE), place=graph.Place("held", (field,)),
                        loan="write", loan_kind="Exclusive", parent_loan="parent"),
    ), graph.GraphTerminator("Call", call, normal_bb="after"))
    finish = _span(source, 3, b"}", b") ")
    after = graph.BasicBlock("after", (
        graph.GraphStmt("LoanEnd", end, loan="write"),
        graph.GraphStmt("LoanEnd", end, loan="read"),
        graph.GraphStmt("LoanEnd", finish, loan="parent"),
    ), graph.GraphTerminator("Return", finish))
    local = graph.LocalDecl("held", "Holder", mutability="Var")
    return graph.OwnershipGraph("relay", "Ok", {"held": local}, "entry", {"entry": entry, "after": after},
                                ordinary_fields={"Holder": {"left": "Var", "right": fixture.right_mutability}})


def matches(source, fixture, result, compiler):
    if not fixture.expected_code:
        return result == ownership.OwnershipResult("accept") and compiler["verdict"] == "ACCEPT"
    if compiler["verdict"] != "REJECT" or result.verdict != "reject":
        return False
    errors = [d for d in compiler["diagnostics"] if d["severity"] == "error"]
    if len(errors) != 1 or errors[0]["code"] != fixture.expected_code:
        return False
    if fixture.expected_code == "L0135":
        origin = FIRST_ARGUMENT
        diagnostic = ownership.OwnershipDiagnostic("LOAN_CONFLICT", "held", _span(source, *WRITE),
                                                   _span(source, *origin))
    else:
        parent_mode = b"inout " if fixture.parent_kind == "Exclusive" else b"borrow "
        # val 字段被拒时，两个固定版本也标记 held 声明。
        origin = (3, b"held", parent_mode)
        diagnostic = ownership.OwnershipDiagnostic("LOAN_IMMUTABLE", "held", _span(source, *WRITE))
    details = errors[0].get("details")
    if not isinstance(details, list):
        return False
    labels = [d.get("location") for d in details
              if isinstance(d, dict) and d.get("kind") == "label"]
    return (result.diagnostics == (diagnostic,)
            and diff.matches_v1_location(errors[0].get("primary"), source, *WRITE)
            and len(labels) == 2
            and all(any(diff.matches_v1_location(loc, source, *anchor) for loc in labels)
                    for anchor in (origin, PARAMETER)))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    compiler = parser.parse_args(argv).compiler.resolve(strict=True)
    records = []
    for case, fixture in FIXTURES.items():
        source = diff.CORPUS / f"projected-reborrow-{case}.ko"
        result = ownership.analyze(build_fixture(source, fixture))
        observed = diff.v1_check(compiler, source, ownership_codes=("L0134", "L0135"))
        records.append({"case": case, "input_sha256": diff.sha256(source), "graph": asdict(result),
                        "fixed_compiler": observed, "matched": matches(source, fixture, result, observed)})
    print(json.dumps({"compiler_sha256": diff.sha256(compiler), "cases": records}, indent=2))
    return 0 if all(record["matched"] for record in records) else 1


if __name__ == "__main__":
    raise SystemExit(main())
