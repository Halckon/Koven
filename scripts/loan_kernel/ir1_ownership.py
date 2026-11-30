"""离线图上整值初始化、移动与同步调用借用分析。"""

from __future__ import annotations

from collections import deque
from dataclasses import dataclass

from scripts.loan_kernel import ir0_graph


@dataclass(frozen=True)
class OwnershipDiagnostic:
    code: str
    local: str
    span: ir0_graph.Span
    conflict_span: ir0_graph.Span | None = None


@dataclass(frozen=True)
class OwnershipResult:
    verdict: str
    diagnostics: tuple[OwnershipDiagnostic, ...] = ()
    detail: str = ""


@dataclass(frozen=True)
class _Loan:
    place: ir0_graph.Place
    kind: str
    span: ir0_graph.Span
    mutable: bool


@dataclass(frozen=True)
class _State:
    unavailable: frozenset[str]
    may_be_live: frozenset[str]
    may_be_dead: frozenset[str]
    may_be_active: frozenset[str]
    may_be_inactive: frozenset[str]

    def merge(self, other: _State) -> _State:
        return _State(
            self.unavailable | other.unavailable,
            self.may_be_live | other.may_be_live,
            self.may_be_dead | other.may_be_dead,
            self.may_be_active | other.may_be_active,
            self.may_be_inactive | other.may_be_inactive,
        )


class _InvalidGraph(ValueError):
    """IR 没有正确标记存储或借用寿命。"""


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
    loans: dict[str, _Loan],
) -> OwnershipResult | None:
    edge_shapes = {"Goto": (True, 0), "Branch": (False, 2), "Return": (False, 0)}
    unsupported = ""
    loan_ends = []
    for name, block in blocks.items():
        term = block.terminator
        expected_edges = edge_shapes.get(term.kind)
        if term.kind == "Call":
            if term.normal_bb is None or term.target is not None or term.targets:
                return OwnershipResult("invalid-graph", detail=f"{name}: Call 边形状无效")
            if term.failure_bb is not None:
                unsupported = unsupported or f"{name}: Call 含失败边"
        elif expected_edges is None:
            unsupported = unsupported or f"{name}: {term.kind} 超出整值分析切片"
        elif ((term.target is not None, len(term.targets)) != expected_edges
              or term.normal_bb is not None or term.failure_bb is not None):
            return OwnershipResult("invalid-graph", detail=f"{name}: {term.kind} 边形状无效")

        for stmt in block.stmts:
            if stmt.kind == "LoanBegin":
                if (stmt.place is None or stmt.local or not stmt.loan
                        or stmt.loan_kind not in ("Shared", "Exclusive", "Reserved") or _has_drop_metadata(stmt)):
                    return OwnershipResult("invalid-graph", detail=f"{name}: LoanBegin 操作数形状无效")
                if stmt.loan in loans:
                    return OwnershipResult("invalid-graph", detail=f"{name}: LoanBegin ID {stmt.loan} 重复声明")
                fields = stmt.place.projections
                if (stmt.parent_loan is not None or stmt.loan_kind == "Reserved"
                        or (fields and (stmt.loan_kind != "Shared" or len(fields) != 1 or not fields[0].isidentifier()))):
                    unsupported = unsupported or f"{name}: LoanBegin 超出同步借用切片"
                local = graph.locals[stmt.place.root]
                if stmt.loan_kind == "Exclusive" and local.mutability not in ("Val", "Var"):
                    return OwnershipResult("invalid-graph", detail=f"{name}: LoanBegin 可变性标记无效")
                loans[stmt.loan] = _Loan(stmt.place, stmt.loan_kind, stmt.span, local.mutability == "Var")
                continue
            if stmt.kind == "LoanEnd":
                if (stmt.place is not None or stmt.local or not stmt.loan or stmt.loan_kind
                        or stmt.parent_loan is not None or _has_drop_metadata(stmt)):
                    return OwnershipResult("invalid-graph", detail=f"{name}: LoanEnd 操作数形状无效")
                loan_ends.append((name, stmt.loan))
                continue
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
                    or _has_drop_metadata(stmt)):
                return OwnershipResult("invalid-graph", detail=f"{name}: {stmt.kind} 操作数形状无效")

    for name, loan in loan_ends:
        if loan not in loans:
            return OwnershipResult("invalid-graph", detail=f"{name}: LoanEnd 没有可达的 LoanBegin {loan}")
    for name, local in sorted(graph.locals.items()):
        if local.mode != "Own" or not local.move_only:
            unsupported = unsupported or f"{name}: 仅支持 owned MoveOnly 局部"
    if unsupported:
        return OwnershipResult("unsupported", detail=unsupported)
    return None


def _has_drop_metadata(stmt: ir0_graph.GraphStmt) -> bool:
    return bool(stmt.drop_policy) or stmt.drop_flag is not None or stmt.flag_value is not None


def _conflict_span(
    place: ir0_graph.Place, shared: bool, active: set[str], loans: dict[str, _Loan],
) -> ir0_graph.Span | None:
    conflicts = (loans[loan] for loan in active if ir0_graph.places_overlap(place, loans[loan].place))
    return min((loan.span for loan in conflicts if not shared or loan.kind == "Exclusive"),
               default=None, key=lambda span: (span.start, span.end))


def _check_access(
    stmt: ir0_graph.GraphStmt, local: str, unavailable: set[str], active: set[str], loans: dict[str, _Loan],
) -> OwnershipDiagnostic | None:
    if stmt.kind == "LoanBegin" and stmt.loan_kind == "Exclusive" and not loans[stmt.loan].mutable:
        return OwnershipDiagnostic("LOAN_IMMUTABLE", local, stmt.span)
    if stmt.kind in ("Move", "LoanBegin") and local in unavailable:
        code = "MOVE_UNAVAILABLE" if stmt.kind == "Move" else "LOAN_UNAVAILABLE"
        return OwnershipDiagnostic(code, local, stmt.span)
    if stmt.kind in ("Init", "Move", "LoanBegin"):
        shared = stmt.kind == "LoanBegin" and stmt.loan_kind == "Shared"
        conflict = _conflict_span(stmt.place, shared, active, loans)
        if conflict is not None:
            return OwnershipDiagnostic("LOAN_CONFLICT", local, stmt.span, conflict_span=conflict)
    return None


def _transfer(
    block: ir0_graph.BasicBlock,
    incoming: _State,
    loans: dict[str, _Loan],
    diagnostics: list[OwnershipDiagnostic] | None = None,
) -> _State:
    unavailable = set(incoming.unavailable)
    live = set(incoming.may_be_live)
    dead = set(incoming.may_be_dead)
    active = set(incoming.may_be_active)
    inactive = set(incoming.may_be_inactive)
    for stmt in block.stmts:
        if stmt.kind == "LoanEnd":
            if diagnostics is not None and stmt.loan in inactive:
                raise _InvalidGraph(f"{block.block_id}: LoanEnd 可能结束未开启的借用 {stmt.loan}")
            active.discard(stmt.loan)
            inactive.add(stmt.loan)
            continue
        name = stmt.place.root if stmt.place is not None else stmt.local
        if diagnostics is not None:
            if stmt.kind == "StorageLive" and name in live:
                raise _InvalidGraph(f"{block.block_id}: StorageLive 可能重复开启局部 {name}")
            if stmt.kind != "StorageLive" and name in dead:
                raise _InvalidGraph(f"{block.block_id}: {stmt.kind} 可能访问未开启的局部 {name}")
            if stmt.kind == "LoanBegin" and stmt.loan in active:
                raise _InvalidGraph(f"{block.block_id}: LoanBegin 可能重复开启借用 {stmt.loan}")
            if stmt.kind == "StorageDead" and _conflict_span(ir0_graph.Place(name), False, active, loans) is not None:
                raise _InvalidGraph(f"{block.block_id}: StorageDead 可能留下局部 {name} 的活跃借用")
            diagnostic = _check_access(stmt, name, unavailable, active, loans)
            if diagnostic is not None:
                diagnostics.append(diagnostic)
        if stmt.kind == "LoanBegin":
            active.add(stmt.loan)
            inactive.discard(stmt.loan)
            continue
        if stmt.kind == "Init":
            unavailable.discard(name)
            continue
        if stmt.kind == "StorageLive":
            live.add(name)
            dead.discard(name)
        elif stmt.kind == "StorageDead":
            live.discard(name)
            dead.add(name)
        unavailable.add(name)
    return _State(frozenset(unavailable), frozenset(live), frozenset(dead), frozenset(active), frozenset(inactive))


def analyze(graph: ir0_graph.OwnershipGraph) -> OwnershipResult:
    """在收敛后的可达状态上检查整值存储、移动和同步借用。"""
    errors = ir0_graph.verify_structure(graph)
    if errors:
        return OwnershipResult("invalid-graph", detail=errors[0])
    blocks = _reachable_blocks(graph)
    loans: dict[str, _Loan] = {}
    invalid = _validate_slice(graph, blocks, loans)
    if invalid is not None:
        return invalid

    # A06 builder 的函数根默认有存储，带显式寿命的局部要由 StorageLive 开启。
    locals_set = frozenset(graph.locals)
    explicit = frozenset(name for name, local in graph.locals.items() if local.scope) | frozenset(
        stmt.local for block in blocks.values() for stmt in block.stmts
        if stmt.kind in ("StorageLive", "StorageDead")
    )
    incoming = {graph.entry: _State(locals_set, locals_set - explicit, explicit, frozenset(), frozenset(loans))}
    pending = deque([graph.entry])
    queued = {graph.entry}
    # 新路径只会增加块入口的可能状态，有限局部保证回边收敛。
    while pending:
        name = pending.popleft()
        queued.remove(name)
        block = blocks[name]
        outgoing = _transfer(block, incoming[name], loans)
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
            outgoing = _transfer(block, incoming[name], loans, diagnostics)
            if block.terminator.kind == "Return":
                remaining = outgoing.may_be_live & explicit
                if remaining:
                    raise _InvalidGraph(f"{name}: Return 可能遗留未关闭的局部 {min(remaining)}")
                if outgoing.may_be_active:
                    raise _InvalidGraph(f"{name}: Return 可能遗留活跃借用 {min(outgoing.may_be_active)}")
    except _InvalidGraph as error:
        return OwnershipResult("invalid-graph", detail=str(error))
    diagnostics.sort(key=lambda diagnostic: (diagnostic.span.start, diagnostic.span.end, diagnostic.local))
    return OwnershipResult("reject" if diagnostics else "accept", tuple(diagnostics))
