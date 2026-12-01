"""离线图上整值初始化、转移、消费与同步调用借用分析。"""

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
    structure_code: str = ""


@dataclass(frozen=True)
class _Loan:
    place: ir0_graph.Place
    kind: str
    span: ir0_graph.Span
    mutable: bool
    parent: str | None


@dataclass(frozen=True)
class _State:
    unavailable: frozenset[str]
    may_be_available: frozenset[str]
    may_be_live: frozenset[str]
    may_be_dead: frozenset[str]
    may_be_active: frozenset[str]
    may_be_reserved: frozenset[str]
    may_be_inactive: frozenset[str]

    def merge(self, other: _State) -> _State:
        return _State(
            self.unavailable | other.unavailable,
            self.may_be_available | other.may_be_available,
            self.may_be_live | other.may_be_live,
            self.may_be_dead | other.may_be_dead,
            self.may_be_active | other.may_be_active,
            self.may_be_reserved | other.may_be_reserved,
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


def _validate_call_results(
    entry: str, blocks: dict[str, ir0_graph.BasicBlock], loans: dict[str, _Loan],
) -> tuple[set[str], str]:
    results: set[str] = set()
    predecessors: dict[str, set[str]] = {}
    for name, block in blocks.items():
        for target in block.terminator.successors():
            predecessors.setdefault(target, set()).add(name)
    for name, block in blocks.items():
        call = block.terminator.borrow_result
        if call is None:
            continue
        normal = block.terminator.normal_bb
        if normal == entry or predecessors[normal] != {name} or block.terminator.failure_bb == normal:
            return results, f"{name}: 借用结果须进入调用唯一的正常后继块"
        args = dict(call.argument_loans)
        source_loan = args[call.source_parameter]
        operands = {stmt.loan for stmt in block.stmts if stmt.kind == "LoanBegin" and stmt.loan_kind == "Shared"}
        if set(args.values()) != operands:
            return results, f"{name}: 返回借用的实参映射须完整对应当前调用块的 Shared loan"
        origin, result = loans[source_loan], loans.get(call.result_loan)
        normal_stmts = blocks[normal].stmts
        first = next(iter(normal_stmts), None)
        if (result is None or first is None or first.kind != "LoanBegin"
                or first.loan != call.result_loan or call.result_loan in results
                or origin.parent is not None or result.kind != "Shared" or result.parent != source_loan
                or result.place != ir0_graph.Place(origin.place.root, origin.place.projections + call.projections)):
            return results, f"{name}: 借用结果未从选定实参的 Shared loan 延续"
        unrelated = set(args.values()) - {source_loan}
        end_prefix = normal_stmts[1:1 + len(unrelated)]
        if {stmt.loan for stmt in end_prefix if stmt.kind == "LoanEnd"} != unrelated:
            return results, f"{name}: 正常返回边须先结束未延续的实参 loan"
        results.add(call.result_loan)
    return results, ""


def _validate_slice(
    graph: ir0_graph.OwnershipGraph, blocks: dict[str, ir0_graph.BasicBlock],
    loans: dict[str, _Loan],
) -> OwnershipResult | None:
    edge_shapes = {"Goto": (True, 0), "Branch": (False, 2), "Return": (False, 0)}
    unsupported = ""
    loan_references = []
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
        if graph.borrow_return is not None and (term.kind not in edge_shapes or block.stmts):
            unsupported = unsupported or f"{name}: 借用结果来源仅支持返回直接参数 Place 的函数"
        if term.return_place is not None and len(term.return_place.projections) > 1:
            unsupported = unsupported or f"{name}: 借用返回 Place 超出一层字段"

        for stmt in block.stmts:
            if stmt.kind == "LoanBegin":
                if (stmt.place is None or stmt.local or not stmt.loan
                        or stmt.loan_kind not in ("Shared", "Exclusive", "Reserved") or _has_drop_metadata(stmt)):
                    return OwnershipResult("invalid-graph", detail=f"{name}: LoanBegin 操作数形状无效")
                if stmt.loan in loans:
                    return OwnershipResult("invalid-graph", detail=f"{name}: LoanBegin ID {stmt.loan} 重复声明")
                fields = stmt.place.projections
                if len(fields) > 1 or (fields and stmt.loan_kind == "Reserved"):
                    unsupported = unsupported or f"{name}: LoanBegin 超出同步借用切片"
                local = graph.locals[stmt.place.root]
                if stmt.loan_kind in ("Exclusive", "Reserved") and local.mutability not in ("Val", "Var"):
                    return OwnershipResult("invalid-graph", detail=f"{name}: LoanBegin 可变性标记无效")
                if stmt.loan_kind == "Reserved" and (local.mutability != "Var" or stmt.parent_loan is not None):
                    unsupported = unsupported or f"{name}: Reserved 仅支持无父借用的可变整值中立槽"
                mutable = local.mutability == "Var"
                if fields:
                    declared = graph.ordinary_fields.get(local.ty)
                    field_mode = declared.get(fields[0]) if declared is not None else None
                    if declared is not None and field_mode is None:
                        unsupported = unsupported or f"{name}: LoanBegin 缺少所选字段的声明"
                    if stmt.loan_kind == "Exclusive" and stmt.parent_loan is None:
                        if not all(isinstance(key, str) and key for key in (stmt.place.root, local.name)):
                            return OwnershipResult("invalid-graph", detail=f"{name}: 字段独占借用缺少根身份或绑定名")
                        if local.mode != "Own" or local.is_temp or field_mode is None:
                            unsupported = unsupported or f"{name}: 字段独占借用需要具名 owned 局部和普通 class 字段声明"
                    # 普通 class 的字段可写性由字段声明决定，val 绑定仍可持有 var 字段。
                    mutable = field_mode == "Var"
                loans[stmt.loan] = _Loan(stmt.place, stmt.loan_kind, stmt.span, mutable, stmt.parent_loan)
                continue
            if stmt.kind in ("LoanEnd", "LoanActivate", "LoanUse"):
                if (stmt.place is not None or stmt.local or not stmt.loan or stmt.loan_kind
                        or stmt.parent_loan is not None or _has_drop_metadata(stmt)):
                    return OwnershipResult("invalid-graph", detail=f"{name}: {stmt.kind} 操作数形状无效")
                loan_references.append((name, stmt.kind, stmt.loan))
                continue
            if stmt.kind in ("StorageLive", "StorageDead"):
                valid_operand = bool(stmt.local) and stmt.place is None
            elif stmt.kind == "Transfer":
                valid_operand = stmt.place is not None and stmt.destination is not None and not stmt.local
                if valid_operand:
                    source, destination = stmt.place, stmt.destination
                    if source.root == destination.root:
                        return OwnershipResult("invalid-graph", detail=f"{name}: Transfer 源和目标须为不同局部")
                    if source.projections or destination.projections:
                        unsupported = unsupported or f"{name}: Transfer 含投影"
                    elif graph.locals[source.root].ty != graph.locals[destination.root].ty:
                        return OwnershipResult("invalid-graph", detail=f"{name}: Transfer 源和目标类型不一致")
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

    call_results, call_error = _validate_call_results(graph.entry, blocks, loans)
    if call_error:
        return OwnershipResult("invalid-graph", detail=call_error)
    for name, kind, loan in loan_references:
        if loan not in loans:
            return OwnershipResult("invalid-graph", detail=f"{name}: {kind} 没有可达的 LoanBegin {loan}")
        if kind == "LoanActivate" and loans[loan].kind != "Reserved":
            return OwnershipResult("invalid-graph", detail=f"{name}: LoanActivate 仅适用于 Reserved 借用 {loan}")
        if kind == "LoanUse" and loan not in call_results:
            return OwnershipResult("invalid-graph", detail=f"{name}: LoanUse 缺少调用结果 {loan}")
    for loan_id, loan in loans.items():
        if loan.parent is None or loan_id in call_results:
            continue
        parent = loans.get(loan.parent)
        if parent is None:
            return OwnershipResult("invalid-graph", detail=f"LoanBegin {loan_id} 没有可达的父借用 {loan.parent}")
        if parent.place.root != loan.place.root:
            return OwnershipResult("invalid-graph", detail=f"LoanBegin {loan_id} 与父借用须为同根")
        if (parent.kind not in ("Shared", "Exclusive") or parent.parent is not None
                or parent.place.projections or len(loan.place.projections) > 1):
            unsupported = unsupported or f"LoanBegin {loan_id} 超出单层重借切片"
        elif loan.place.projections:
            ty = graph.locals[loan.place.root].ty
            if loan.place.projections[0] not in graph.ordinary_fields.get(ty, {}):
                unsupported = unsupported or f"LoanBegin {loan_id} 缺少普通 class 的字段声明"
    for name, local in sorted(graph.locals.items()):
        if graph.borrow_return is not None:
            if local.mode != "Borrow" or local.scope or local.is_temp:
                unsupported = unsupported or f"{name}: 返回来源探针需要稳定 Borrow 参数"
        elif local.mode != "Own" or not local.move_only:
            unsupported = unsupported or f"{name}: 仅支持 owned MoveOnly 局部"
    if unsupported:
        return OwnershipResult("unsupported", detail=unsupported)
    return None


def _has_drop_metadata(stmt: ir0_graph.GraphStmt) -> bool:
    return bool(stmt.drop_policy) or stmt.drop_flag is not None or stmt.flag_value is not None


def _conflict_span(
    place: ir0_graph.Place, shared: bool, active: set[str], reserved: set[str], loans: dict[str, _Loan],
    *, skip_loan: str | None = None,
) -> ir0_graph.Span | None:
    candidates = active if shared or not reserved else active | reserved
    # 已激活的 Reserved ID 位于 active 中，按 Exclusive 处理。
    conflicts = (loans[loan].span for loan in candidates
                 if loan != skip_loan and (not shared or loans[loan].kind != "Shared")
                 and ir0_graph.places_overlap(place, loans[loan].place))
    return min(conflicts, default=None, key=lambda span: (span.start, span.end))


def _check_access(
    stmt: ir0_graph.GraphStmt, local: str, unavailable: set[str], active: set[str], reserved: set[str],
    loans: dict[str, _Loan],
) -> OwnershipDiagnostic | None:
    if stmt.kind == "LoanBegin" and stmt.loan_kind == "Exclusive":
        # 重借的权限来自直接父借用；即使调用者的槽可变，Shared 形参仍只能只读转借。
        loan = loans[stmt.loan]
        writable = loan.mutable
        if loan.parent is not None:
            writable = loans[loan.parent].kind == "Exclusive" and (not loan.place.projections or loan.mutable)
        if not writable:
            return OwnershipDiagnostic("LOAN_IMMUTABLE", local, stmt.span)
    if stmt.kind in ("Move", "Transfer", "LoanBegin") and local in unavailable:
        code = "LOAN_UNAVAILABLE" if stmt.kind == "LoanBegin" else "MOVE_UNAVAILABLE"
        return OwnershipDiagnostic(code, local, stmt.span)
    if stmt.kind in ("Init", "Move", "Transfer", "LoanBegin"):
        # 建立 receiver reservation 时仍请求独占权限，成功后才允许后续 Shared。
        shared = stmt.kind == "LoanBegin" and stmt.loan_kind == "Shared"
        # 重借沿已验证的直接父权限访问，同根其他活跃子仍参加冲突检查。
        conflict = _conflict_span(stmt.place, shared, active, reserved, loans, skip_loan=stmt.parent_loan)
        if conflict is not None:
            return OwnershipDiagnostic("LOAN_CONFLICT", local, stmt.span, conflict_span=conflict)
    if stmt.kind == "Transfer":
        conflict = _conflict_span(stmt.destination, False, active, reserved, loans)
        if conflict is not None:
            return OwnershipDiagnostic("LOAN_CONFLICT", stmt.destination.root, stmt.span, conflict_span=conflict)
    return None


def _transfer(
    block: ir0_graph.BasicBlock,
    incoming: _State,
    loans: dict[str, _Loan],
    children: dict[str, list[str]],
    diagnostics: list[OwnershipDiagnostic] | None = None, *, require_empty_init: bool = False,
) -> _State:
    unavailable = set(incoming.unavailable)
    available = set(incoming.may_be_available)
    live = set(incoming.may_be_live)
    dead = set(incoming.may_be_dead)
    active = set(incoming.may_be_active)
    reserved = set(incoming.may_be_reserved)
    inactive = set(incoming.may_be_inactive)
    for stmt in block.stmts:
        if stmt.kind == "LoanUse":
            if diagnostics is not None and stmt.loan in inactive:
                raise _InvalidGraph(f"{block.block_id}: LoanUse 可能使用已关闭或未开启的结果 {stmt.loan}")
            continue
        if stmt.kind == "LoanActivate":
            if diagnostics is not None:
                if stmt.loan not in reserved or stmt.loan in inactive or stmt.loan in active:
                    raise _InvalidGraph(f"{block.block_id}: LoanActivate 须在所有路径上激活仍处于 Reserved 的 {stmt.loan}")
                receiver = loans[stmt.loan]
                shared = {loan for loan in active if loans[loan].kind == "Shared"}
                argument = _conflict_span(receiver.place, False, shared, set(), loans, skip_loan=stmt.loan)
                if argument is not None:
                    diagnostics.append(OwnershipDiagnostic("LOAN_ACTIVATION_CONFLICT", receiver.place.root,
                                                          argument, conflict_span=receiver.span))
            reserved.discard(stmt.loan)
            active.add(stmt.loan)
            inactive.discard(stmt.loan)
            continue
        if stmt.kind == "LoanEnd":
            if diagnostics is not None:
                if stmt.loan in inactive:
                    raise _InvalidGraph(f"{block.block_id}: LoanEnd 可能结束未开启的借用 {stmt.loan}")
                if stmt.loan in reserved:
                    raise _InvalidGraph(f"{block.block_id}: LoanEnd 须在正常路径上结束已激活的 {stmt.loan}")
                child = min((loan for loan in children.get(stmt.loan, ()) if loan in active), default=None)
                if child is not None:
                    raise _InvalidGraph(f"{block.block_id}: LoanEnd {stmt.loan} 仍有活跃子借用 {child}")
            active.discard(stmt.loan)
            reserved.discard(stmt.loan)
            inactive.add(stmt.loan)
            continue
        name = stmt.place.root if stmt.place is not None else stmt.local
        if diagnostics is not None:
            if stmt.kind == "StorageLive" and name in live:
                raise _InvalidGraph(f"{block.block_id}: StorageLive 可能重复开启局部 {name}")
            if stmt.kind != "StorageLive" and name in dead:
                raise _InvalidGraph(f"{block.block_id}: {stmt.kind} 可能访问未开启的局部 {name}")
            if require_empty_init and stmt.kind == "Init" and name in available:
                raise _InvalidGraph(f"{block.block_id}: Init 可能覆盖 {name} 的现有资源")
            if stmt.kind == "LoanBegin" and (stmt.loan in active or stmt.loan in reserved):
                raise _InvalidGraph(f"{block.block_id}: LoanBegin 可能重复开启借用 {stmt.loan}")
            if stmt.kind == "LoanBegin" and stmt.parent_loan in inactive:
                raise _InvalidGraph(f"{block.block_id}: LoanBegin {stmt.loan} 的父借用 {stmt.parent_loan} 可能不活跃")
            if (stmt.kind == "StorageDead"
                    and _conflict_span(ir0_graph.Place(name), False, active, reserved, loans) is not None):
                raise _InvalidGraph(f"{block.block_id}: StorageDead 可能留下局部 {name} 的活跃借用")
            if stmt.kind == "Transfer":
                destination = stmt.destination.root
                if destination in dead:
                    raise _InvalidGraph(f"{block.block_id}: Transfer 目标存储 {destination} 可能未开启")
                if destination in available:
                    raise _InvalidGraph(f"{block.block_id}: Transfer 目标 {destination} 可能仍持有资源")
            diagnostic = _check_access(stmt, name, unavailable, active, reserved, loans)
            if diagnostic is not None:
                diagnostics.append(diagnostic)
        if stmt.kind == "LoanBegin":
            if stmt.loan_kind == "Reserved":
                reserved.add(stmt.loan)
                active.discard(stmt.loan)
            else:
                active.add(stmt.loan)
            inactive.discard(stmt.loan)
            continue
        if stmt.kind == "Init":
            unavailable.discard(name)
            available.add(name)
            continue
        if stmt.kind == "Transfer":
            destination = stmt.destination.root
            # 目标只在源确实持值的路径上接收资源，错误恢复也保留合流处的两种可能。
            if name in unavailable:
                unavailable.add(destination)
            else:
                unavailable.discard(destination)
            if name in available:
                available.add(destination)
            else:
                available.discard(destination)
        elif stmt.kind == "StorageLive":
            live.add(name)
            dead.discard(name)
        elif stmt.kind == "StorageDead":
            live.discard(name)
            dead.add(name)
        unavailable.add(name)
        available.discard(name)
    return _State(frozenset(unavailable), frozenset(available), frozenset(live), frozenset(dead),
                  frozenset(active), frozenset(reserved), frozenset(inactive))


def analyze(graph: ir0_graph.OwnershipGraph, *, require_empty_init: bool = False) -> OwnershipResult:
    """在收敛后的可达状态上检查整值存储、转移、移动和同步借用。"""
    errors = ir0_graph.verify_structure(graph)
    if errors:
        return OwnershipResult("invalid-graph", detail=errors[0], structure_code=errors[0].partition(":")[0])
    blocks = _reachable_blocks(graph)
    loans: dict[str, _Loan] = {}
    invalid = _validate_slice(graph, blocks, loans)
    if invalid is not None:
        return invalid
    children: dict[str, list[str]] = {}
    for loan_id, loan in loans.items():
        if loan.parent is not None:
            children.setdefault(loan.parent, []).append(loan_id)

    # A06 builder 的函数根默认有存储，带显式寿命的局部要由 StorageLive 开启。
    locals_set = frozenset(graph.locals)
    explicit = frozenset(name for name, local in graph.locals.items() if local.scope) | frozenset(
        stmt.local for block in blocks.values() for stmt in block.stmts
        if stmt.kind in ("StorageLive", "StorageDead")
    )
    incoming = {graph.entry: _State(locals_set, frozenset(), locals_set - explicit, explicit,
                                    frozenset(), frozenset(), frozenset(loans))}
    pending = deque([graph.entry])
    queued = {graph.entry}
    # 新路径只会增加块入口的可能状态，有限局部保证回边收敛。
    while pending:
        name = pending.popleft()
        queued.remove(name)
        block = blocks[name]
        outgoing = _transfer(block, incoming[name], loans, children)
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
            outgoing = _transfer(block, incoming[name], loans, children, diagnostics, require_empty_init=require_empty_init)
            if block.terminator.kind == "Return":
                remaining = outgoing.may_be_live & explicit
                if remaining:
                    raise _InvalidGraph(f"{name}: Return 可能遗留未关闭的局部 {min(remaining)}")
                remaining_loans = outgoing.may_be_active | outgoing.may_be_reserved
                if remaining_loans:
                    raise _InvalidGraph(f"{name}: Return 可能遗留活跃借用 {min(remaining_loans)}")
                contract = graph.borrow_return
                place = block.terminator.return_place
                if contract is not None and place.root != contract.source:
                    diagnostics.append(OwnershipDiagnostic(
                        "RETURN_ORIGIN_MISMATCH", place.root, block.terminator.span, contract.source_span,
                    ))
    except _InvalidGraph as error:
        return OwnershipResult("invalid-graph", detail=str(error))
    diagnostics.sort(key=lambda diagnostic: (diagnostic.span.start, diagnostic.span.end, diagnostic.local))
    return OwnershipResult("reject" if diagnostics else "accept", tuple(diagnostics))
