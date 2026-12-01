"""离线核对单个 owned MoveOnly 参数的普通字段 Value 读取与整值消费。"""

from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
import json
from pathlib import Path

from . import ir0_graph as graph
from . import ir1_cleanup
from . import kernel_differential as tdv


@dataclass(frozen=True)
class Field:
    ty: str  # 已实例化的字段类型身份
    span: graph.Span


@dataclass(frozen=True)
class Owner:
    name: str
    ty: str
    span: graph.Span
    fields: dict[str, Field]


@dataclass(frozen=True)
class ValueUse:
    place: graph.Place
    span: graph.Span  # 字段名或整值实参的源码位置
    parameter: graph.Span  # 已选 Value 形参的声明范围


@dataclass(frozen=True)
class Result:
    verdict: str
    code: str = ""
    span: graph.Span | None = None
    field: graph.Span | None = None
    parameter: graph.Span | None = None
    moved_at: graph.Span | None = None
    cleanup: ir1_cleanup.CleanupResult | None = None


def _token_span(span: graph.Span) -> bool:
    return 0 <= span.start < span.end


def analyze(owner: Owner, copyable: dict[str, bool], uses: list[ValueUse]) -> Result:
    """输入仅含直线 Value 用途。先核对投影和能力，再按用途顺序检查 owner 是否可用。"""
    if not owner.name or not owner.ty or not _token_span(owner.span):
        return Result("invalid-input", "INVALID_OWNER", owner.span)
    for field in owner.fields.values():
        if not _token_span(field.span):
            return Result("invalid-input", "INVALID_FIELD_SPAN", field.span)

    # 源码操作数按求值顺序交付；先校验整份输入，避免将错序的消费与读取解释为合法程序。
    previous_end = 0
    for use in uses:
        if use.place.root != owner.name or not _token_span(use.span):
            return Result("invalid-input", "INVALID_PLACE", use.span)
        if use.span.start < previous_end:
            return Result("invalid-input", "INVALID_USE_ORDER", use.span)
        previous_end = use.span.end
        if not _token_span(use.parameter):
            return Result("invalid-input", "INVALID_PARAMETER_SPAN", use.parameter)

    if copyable.get(owner.ty) is not False:
        return Result("unsupported", "REQUIRES_MOVE_ONLY_OWNER", owner.span)
    for use in uses:
        path = use.place.projections
        if len(path) > 1:
            return Result("unsupported", "NESTED_PROJECTION", use.span)
        if path and path[0] not in owner.fields:
            return Result("invalid-input", "UNKNOWN_FIELD", use.span)
        if path:
            field = owner.fields[path[0]]
            if type(copyable.get(field.ty)) is not bool:
                return Result("unsupported", "UNKNOWN_FIELD_CAPABILITY", use.span)

    root = graph.Place(owner.name)
    statements = [graph.GraphStmt("Init", owner.span, place=root)]
    moved_at = None
    for use in uses:
        if moved_at is not None:
            return Result("reject", "L0131", use.span, parameter=use.parameter, moved_at=moved_at)
        if use.place.projections:
            field = owner.fields[use.place.projections[0]]
            if not copyable[field.ty]:
                return Result("reject", "L0132", use.span, field.span, use.parameter)
        else:
            moved_at = use.span
            statements.append(graph.GraphStmt("Move", use.span, place=root))

    # 成功的字段复制不转移资源；由已有整值图独立确定正常出口清理义务。
    end = (uses[-1].span if uses else owner.span).end
    block = graph.BasicBlock("entry", tuple(statements), graph.GraphTerminator("Return", graph.Span(end, end)))
    ir = graph.OwnershipGraph("field-values", "Ok", {owner.name: graph.LocalDecl(owner.name, owner.ty)},
                              "entry", {"entry": block})
    plan = ir1_cleanup.plan_cleanup(ir)
    return Result("accept", cleanup=plan) if plan.verdict == "accept" else Result(plan.verdict, plan.code)


PAIR = "Pair<Resource, Int>"
CAPABILITIES = {PAIR: False, "Resource": False, "Int": True}
STRUCTURAL = tdv.MODEL_ROOT.parents[1] / "crates/lang-frontend/tests/fixtures/phase3/structural-fail"


@dataclass(frozen=True)
class Call:
    member: str
    callee: str
    parameter_line: int
    parameter: str

    def argument(self, line):
        return (line, self.member, "pair.") if self.member else (line, "pair", self.callee + "(")

    def declaration(self):
        return self.parameter_line, self.parameter, self.callee + "("


@dataclass(frozen=True)
class Fixture:
    owner_line: int
    calls: tuple[Call, ...]  # 紧跟 owner 声明，每行一个已解析的 Value 调用
    expected: str


WHOLE = Call("", "take", 3, f"own item: {PAIR}")
COPY = Call("second", "take", 3, "own number: Int")
FIXTURES = {
    STRUCTURAL / "partial-move.ko": Fixture(4, (Call("first", "take", 3, "own item: Resource"),), "L0132"),
    tdv.CORPUS / "field-move-copyable-read.ko": Fixture(4, (COPY, COPY), "retained"),
    tdv.CORPUS / "field-move-whole-consume.ko": Fixture(4, (WHOLE,), "consumed"),
    tdv.CORPUS / "field-move-read-after-consume.ko": Fixture(
        5, (WHOLE, Call("second", "number", 4, "own value: Int")), "L0131"),
}


def _span(source: Path, line: int, token: str, prefix: str) -> graph.Span:
    point = tdv.source_span(source, line, token.encode(), prefix.encode())
    if point is None:
        raise ValueError(f"{source.name}:{line}: 缺少唯一锚点 {prefix + token}")
    return graph.Span(point[1], point[2])


def _matches_diagnostic(source: Path, compiler_result: dict, result: Result, fixture: Fixture) -> bool:
    errors = [d for d in compiler_result["diagnostics"] if d["severity"] == "error"]
    failing_call = fixture.calls[-1]
    line, token, prefix = failing_call.argument(fixture.owner_line + len(fixture.calls))
    if (len(errors) != 1 or errors[0]["code"] != fixture.expected or result.code != fixture.expected
            or result.cleanup is not None or result.span != _span(source, line, token, prefix)
            or not tdv.matches_v1_location(errors[0].get("primary"), source, line, token.encode(), prefix.encode())):
        return False
    details = errors[0].get("details")
    if not isinstance(details, list):
        return False
    labels = [item for item in details if isinstance(item, dict) and item.get("kind") == "label"]
    if fixture.expected == "L0132":
        code, start, end = source.with_suffix(".diag").read_text().split()
        if code != result.code or result.span != graph.Span(int(start), int(end)):
            return False
        origin = ("non-Copyable component declared here", 2, failing_call.member, "val ", result.field)
    else:
        origin = ("value was moved here", *fixture.calls[0].argument(fixture.owner_line + 1), result.moved_at)
    anchors = (origin, ("selected parameter declared here", *failing_call.declaration(), result.parameter))
    return len(labels) == len(anchors) and all(
        actual == _span(source, line, token, prefix) and any(
            label.get("message") == message
            and tdv.matches_v1_location(label.get("location"), source, line, token.encode(), prefix.encode())
            for label in labels)
        for message, line, token, prefix, actual in anchors)


def compare(compiler: Path, source: Path, fixture: Fixture) -> dict:
    """语料独立提供类型与形参身份，对照器核验主位置、两处声明及清理归属。"""
    owner = Owner("pair", PAIR, _span(source, fixture.owner_line, "pair", "own "), {
        "first": Field("Resource", _span(source, 2, "first", "val ")),
        "second": Field("Int", _span(source, 2, "second", "val ")),
    })
    uses = []
    for line, call in enumerate(fixture.calls, start=fixture.owner_line + 1):
        place = graph.Place("pair", (call.member,) if call.member else ())
        uses.append(ValueUse(place, _span(source, *call.argument(line)), _span(source, *call.declaration())))
    result = analyze(owner, CAPABILITIES, uses)
    rejection_codes = ("L0131", "L0132")
    compiler_result = tdv.v1_check(compiler, source, ownership_codes=rejection_codes)
    verdict = compiler_result["verdict"]
    expected = fixture.expected
    if verdict in ("ERROR", "TIMEOUT"):
        status = "tool_error"
    elif verdict not in tdv.COMPARABLE_VERDICTS or result.verdict not in ("accept", "reject"):
        status = "not_compared"
    elif result.verdict.upper() != verdict:
        status = "verdict_mismatch"
    elif (expected in rejection_codes) != (verdict == "REJECT"):
        status = "expectation_mismatch"
    elif verdict == "REJECT":
        status = "matched" if _matches_diagnostic(source, compiler_result, result, fixture) else "diagnostic_mismatch"
    else:
        expected_owners = ["pair"] if expected == "retained" else []
        status = "matched" if [action.owner for action in result.cleanup.actions] == expected_owners else "cleanup_mismatch"
    return {"case": source.stem, "source_sha256": tdv.sha256(source), "expected": expected,
            "fixed_compiler": compiler_result, "field_values": asdict(result), "status": status, "matched": status == "matched"}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--compiler", type=Path, required=True)
    compiler = parser.parse_args(argv).compiler.resolve(strict=True)
    cases = [compare(compiler, source, fixture) for source, fixture in FIXTURES.items()]
    print(json.dumps({"scope": "offline-single-owner-field-values", "compiler_sha256": tdv.sha256(compiler),
                      "cases": cases}, ensure_ascii=True, indent=2))
    return 0 if all(case["matched"] for case in cases) else 1


if __name__ == "__main__":
    raise SystemExit(main())
