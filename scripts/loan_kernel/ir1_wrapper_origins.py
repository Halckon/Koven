"""离线验证一层具名包装的 Shared 来源。中立函数体手写，.ko 只供编译器和字节锚点使用。

leaf 返回一个 Borrow 形参的稳定字段，包装体在一个或两个正常出口调用同一 leaf，
按位置传递两个 Borrow 形参。直线 caller 复用 A09 的显式 last-use 和正常返回边。
"""

from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
import json
from pathlib import Path

from . import ir0_graph as graph
from . import ir1_borrow_returns as direct
from . import ir1_ownership as ownership
from . import kernel_differential as tdv


CORPUS = tdv.CORPUS
_span = direct._span


@dataclass(frozen=True)
class Fixture:
    leaf_parameters: tuple[str, str] = ("spare", "selected")
    leaf_from: str = "selected"
    leaf_body: graph.Place = graph.Place("selected", ("name",))
    wrapper_from: str = "source"
    # 每个正常出口上的 leaf 调用；实参按位置排列，取值为包装函数的形参身份。
    calls: tuple[tuple[str, str], ...] = (("second", "source"),)
    move_while_live: str = ""
    move_after_use: str = ""
    # 按 wrapper 形参位置排列的 caller 局部身份。
    actuals: tuple[str, str] = ("source", "other")


FIXTURES = {
    "wrapper-origin-last-use": Fixture(move_while_live="other", move_after_use="source"),
    "wrapper-origin-live-source": Fixture(move_while_live="source"),
    "wrapper-origin-wrong-branch": Fixture(calls=(("second", "source"), ("source", "second"))),
    "wrapper-origin-wrong-leaf": Fixture(leaf_body=graph.Place("spare", ("name",))),
}


def _function(source, name, line, parameters, declared, blocks):
    contract = graph.BorrowReturn(declared, _span(source, line, declared.encode(), b"borrow "))
    locals_by_name = {p: graph.LocalDecl(p, "Holder", mode="Borrow") for p in parameters}
    return graph.OwnershipGraph(name, "Ok", locals_by_name, "entry", blocks, contract)


def _return(block, span, place):
    return graph.BasicBlock(block, (), graph.GraphTerminator("Return", span, return_place=place))


def analyze_fixture(source: Path, fixture: Fixture) -> ownership.OwnershipResult:
    """先验证 leaf 的实际返回，再将该 Place 重定位到每个调用的实参。"""
    wrapper_parameters = ("source", "second")
    if (len(fixture.leaf_parameters) != 2 or len(set(fixture.leaf_parameters)) != 2
            or fixture.leaf_from not in fixture.leaf_parameters
            or fixture.leaf_body.root not in fixture.leaf_parameters
            or len(fixture.leaf_body.projections) != 1
            or fixture.wrapper_from not in wrapper_parameters
            or len(fixture.calls) not in (1, 2)
            or any(len(args) != 2 or not set(args) <= set(wrapper_parameters) for args in fixture.calls)):
        return ownership.OwnershipResult("unsupported", detail="需要两个 Borrow 形参、一个字段和一至两个返回调用")

    returned = fixture.leaf_body
    expression = ".".join((returned.root, *returned.projections)).encode()
    leaf_return = _return("entry", _span(source, 3, expression, b"= "), returned)
    leaf = _function(source, "leaf", 3, fixture.leaf_parameters, fixture.leaf_from, {"entry": leaf_return})
    result = ownership.analyze(leaf)
    if result.verdict != "accept":
        return result

    branched = len(fixture.calls) == 2
    blocks = {}
    if branched:
        condition = _span(source, 5, b"flag", b"if (")
        blocks["entry"] = graph.BasicBlock("entry", (), graph.GraphTerminator(
            "Branch", condition, targets=("early", "final"),
        ))
    for index, actuals in enumerate(fixture.calls):
        arguments = dict(zip(fixture.leaf_parameters, actuals))
        forwarded = graph.Place(arguments[returned.root], returned.projections)
        call_text = f"leaf({', '.join(actuals)})".encode()
        if branched:
            block, span = ("early", "final")[index], _span(source, 5 + index, call_text, b"return ")
        else:
            block, span = "entry", _span(source, 4, call_text, b"= ")
        blocks[block] = _return(block, span, forwarded)
    wrapper = _function(source, "nameOf", 4, wrapper_parameters, fixture.wrapper_from, blocks)
    result = ownership.analyze(wrapper)
    if result.verdict != "accept" or not fixture.move_while_live:
        return result
    if branched:
        return ownership.OwnershipResult("unsupported", detail="caller 仅对照直线包装函数")
    if len(fixture.actuals) != 2 or not set(fixture.actuals) <= {"source", "other"}:
        return ownership.OwnershipResult("unsupported", detail="caller 需要两个已解析的局部实参")
    caller = direct.Fixture(wrapper.borrow_return.source, fixture.move_while_live, fixture.move_after_use)
    return ownership.analyze(direct.build_caller(source, caller, wrapper, actuals=fixture.actuals))


# 预期分类和主、关联锚点仅用于比较，分析器不读取。
EXPECTED = {
    "wrapper-origin-last-use": None,
    "wrapper-origin-live-source": ("L0135", "LOAN_CONFLICT", "source",
                                  (10, b"source", b"consume("), (9, b"source", b"nameOf(")),
    "wrapper-origin-wrong-branch": ("L0162", "RETURN_ORIGIN_MISMATCH", "second",
                                   (6, b"leaf(source, second)", b"return "), (4, b"source", b"borrow ")),
    "wrapper-origin-wrong-leaf": ("L0162", "RETURN_ORIGIN_MISMATCH", "spare",
                                 (3, b"spare.name", b"= "), (3, b"selected", b"borrow ")),
}


def matches_graph(source, result):
    expected = EXPECTED[source.stem]
    if expected is None:
        return result.verdict == "accept"
    _, code, local, primary, related = expected
    return result.verdict == "reject" and result.diagnostics == (
        ownership.OwnershipDiagnostic(code, local, _span(source, *primary), _span(source, *related)),
    )


def matches_compiler(source, result):
    expected = EXPECTED[source.stem]
    if expected is None:
        return result["verdict"] == "ACCEPT"
    if result["verdict"] != "REJECT":
        return False
    code, _, _, primary, related = expected
    errors = [d for d in result["diagnostics"] if d["severity"] == "error"]
    if len(errors) != 1 or errors[0]["code"] != code:
        return False
    labels = errors[0].get("details")
    return (tdv.matches_v1_location(errors[0].get("primary"), source, *primary)
            and isinstance(labels, list)
            and any(isinstance(label, dict) and label.get("kind") == "label"
                    and tdv.matches_v1_location(label.get("location"), source, *related) for label in labels))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--compiler", type=Path, required=True)
    compiler = parser.parse_args(argv).compiler.resolve(strict=True)
    cases = []
    for name, fixture in FIXTURES.items():
        source = CORPUS / f"{name}.ko"
        v1 = tdv.v1_check(compiler, source, ownership_codes=("L0135", "L0162"))
        result = analyze_fixture(source, fixture)
        comparable = v1["verdict"] in ("ACCEPT", "REJECT") and result.verdict in ("accept", "reject")
        matched = comparable and matches_graph(source, result) and matches_compiler(source, v1)
        cases.append({
            "case": name, "input_sha256": tdv.sha256(source), "neutral_input": asdict(fixture),
            "fixed_compiler": v1, "graph": asdict(result), "compared": comparable, "matched": matched,
        })
    sources = ("ir0_graph.py", "ir1_ownership.py", "ir1_borrow_returns.py", "ir1_wrapper_origins.py",
               "kernel_differential.py")
    print(json.dumps({
        "scope": "offline-one-named-wrapper-shared-origin", "compiler_sha256": tdv.sha256(compiler),
        "source_sha256": {name: tdv.sha256(Path(__file__).with_name(name)) for name in sources}, "cases": cases,
    }, ensure_ascii=False, indent=2))
    return 0 if all(case["matched"] for case in cases) else 1


if __name__ == "__main__":
    raise SystemExit(main())
