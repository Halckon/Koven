"""离线图上整值初始化与移动分析。局部值与显式词法存储各有状态。"""

from __future__ import annotations

from collections import deque
from dataclasses import dataclass

from scripts.loan_kernel import ir0_graph


@dataclass(frozen=True)
class OwnershipDiagnostic:
    code: str
    local: str
    span: ir0_graph.Span


@dataclass(frozen=True)
class OwnershipResult:
    verdict: str
    diagnostics: tuple[OwnershipDiagnostic, ...] = ()
    detail: str = ""


@dataclass(frozen=True)
class _State:
    unavailable: frozenset[str]
    may_be_live: frozenset[str]
    may_be_dead: frozenset[str]

    def merge(self, other: _State) -> _State:
        return _State(
            self.unavailable | other.unavailable,
            self.may_be_live | other.may_be_live,
            self.may_be_dead | other.may_be_dead,
        )


class _InvalidStorage(ValueError):
    """IR 没有正确标记局部存储寿命。"""


def _reachable_blocks(graph: ir0_graph.OwnershipGraph) -> dict[str, ir0_graph.BasicBlock]:
    blocks = {}
    pending = deque([graph.entry])
    while pending:
        name = pending.popleft()
        if name in blocks:
            continue
        block = blocks[name] = graph.blocks[name]
        pending.extend(block.terminator.successors())
    return blocks


def _validate_slice(
    graph: ir0_graph.OwnershipGraph, blocks: dict[str, ir0_graph.BasicBlock],
) -> OwnershipResult | None:
    edge_shapes = {"Goto": (True, 0), "Branch": (False, 2), "Return": (False, 0)}
    unsupported = ""
    for name, block in blocks.items():
        term = block.terminator
        expected_edges = edge_shapes.get(term.kind)
        if expected_edges is None:
            unsupported = unsupported or f"{name}: {term.kind} 超出整值分析切片"
        elif ((term.target is not None, len(term.targets)) != expected_edges
              or term.normal_bb is not None or term.failure_bb is not None):
            return OwnershipResult("invalid-graph", detail=f"{name}: {term.kind} 边形状无效")

        for stmt in block.stmts:
            if stmt.kind in ("StorageLive", "StorageDead"):
                valid_operand = bool(stmt.local) and stmt.place is None
            elif stmt.kind in ("Init", "Move"):
                valid_operand = stmt.place is not None and not stmt.local
                if valid_operand and stmt.place.projections:
                    unsupported = unsupported or f"{name}: {stmt.kind} 含投影"
            else:
                unsupported = unsupported or f"{name}: {stmt.kind} 超出整值分析切片"
                continue
            if (not valid_operand or stmt.loan or stmt.loan_kind or stmt.parent_loan is not None
                    or stmt.drop_policy or stmt.drop_flag is not None or stmt.flag_value is not None):
                return OwnershipResult("invalid-graph", detail=f"{name}: {stmt.kind} 操作数形状无效")

    for name, local in sorted(graph.locals.items()):
        if local.mode != "Own" or not local.move_only:
            unsupported = unsupported or f"{name}: 仅支持 owned MoveOnly 局部"
    if unsupported:
        return OwnershipResult("unsupported", detail=unsupported)
    return None


def _transfer(
    block: ir0_graph.BasicBlock,
    incoming: _State,
    diagnostics: list[OwnershipDiagnostic] | None = None,
) -> _State:
    unavailable = set(incoming.unavailable)
    live = set(incoming.may_be_live)
    dead = set(incoming.may_be_dead)
    for stmt in block.stmts:
        name = stmt.place.root if stmt.place is not None else stmt.local
        if diagnostics is not None:
            if stmt.kind == "StorageLive" and name in live:
                raise _InvalidStorage(f"{block.block_id}: StorageLive 可能重复开启局部 {name}")
            if stmt.kind != "StorageLive" and name in dead:
                raise _InvalidStorage(f"{block.block_id}: {stmt.kind} 可能访问未开启的局部 {name}")
        if stmt.kind == "Init":
            unavailable.discard(name)
            continue
        if stmt.kind == "StorageLive":
            live.add(name)
            dead.discard(name)
        elif stmt.kind == "StorageDead":
            live.discard(name)
            dead.add(name)
        if stmt.kind == "Move" and name in unavailable and diagnostics is not None:
            diagnostics.append(OwnershipDiagnostic("MOVE_UNAVAILABLE", name, stmt.span))
        unavailable.add(name)
    return _State(frozenset(unavailable), frozenset(live), frozenset(dead))


def analyze(graph: ir0_graph.OwnershipGraph) -> OwnershipResult:
    """在收敛后的可达状态上检查存储标记与 Move。所有值从未初始化开始。"""
    errors = ir0_graph.verify_structure(graph)
    if errors:
        return OwnershipResult("invalid-graph", detail=errors[0])
    blocks = _reachable_blocks(graph)
    invalid = _validate_slice(graph, blocks)
    if invalid is not None:
        return invalid

    # A06 builder 的函数根默认有存储，带显式寿命的局部要由 StorageLive 开启。
    locals_set = frozenset(graph.locals)
    explicit = frozenset(name for name, local in graph.locals.items() if local.scope) | frozenset(
        stmt.local for block in blocks.values() for stmt in block.stmts
        if stmt.kind in ("StorageLive", "StorageDead")
    )
    incoming = {graph.entry: _State(locals_set, locals_set - explicit, explicit)}
    pending = deque([graph.entry])
    queued = {graph.entry}
    # 新路径只会增加块入口的可能状态，有限局部保证回边收敛。
    while pending:
        name = pending.popleft()
        queued.remove(name)
        block = blocks[name]
        outgoing = _transfer(block, incoming[name])
        for successor in block.terminator.successors():
            previous = incoming.get(successor)
            combined = outgoing if previous is None else previous.merge(outgoing)
            if combined == previous:
                continue
            incoming[successor] = combined
            if successor not in queued:
                pending.append(successor)
                queued.add(successor)

    # 收敛前的状态可能尚未包含其他前驱，诊断在最终状态上统一生成。
    diagnostics: list[OwnershipDiagnostic] = []
    try:
        for name, block in blocks.items():
            outgoing = _transfer(block, incoming[name], diagnostics)
            if block.terminator.kind == "Return":
                remaining = outgoing.may_be_live & explicit
                if remaining:
                    raise _InvalidStorage(f"{name}: Return 可能遗留未关闭的局部 {min(remaining)}")
    except _InvalidStorage as error:
        return OwnershipResult("invalid-graph", detail=str(error))
    diagnostics.sort(key=lambda diagnostic: (diagnostic.span.start, diagnostic.span.end, diagnostic.local))
    return OwnershipResult("reject" if diagnostics else "accept", tuple(diagnostics))
