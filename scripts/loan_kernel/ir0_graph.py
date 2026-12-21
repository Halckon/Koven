"""IR0 所有权图最小规格原型、分层校验器与故障注入检验。

非规范、不被编译器引用。对齐 docs/proposals/ir0-ownership-graph-draft.md §2：
- 第一层（verify_structure）：仅校验图结构完好性（CFG 终结符、Span/DesugarOrigin、
  LocalId/LoanId 闭合、FatalAbort 无后继、拒绝 Poisoned 图进入 Phase 3/IR4），
  不把用户源码所有权错误误判为内部图损坏。
- 第二层（verify_ir2_invariants）：在已构图且完成 IR2 析构展开的图上校验
  MoveOnly 恰好一次消费/析构（正常返回与可路由 failure_bb 路径，FatalAbort 不要求析构）、
  Conditional(DropFlagId) 与 LexicalRequired 正交组合，以及 LoanBegin/LoanActivate/LoanEnd
  两阶段借用激活冲突。
"""
from __future__ import annotations

from collections import deque
from dataclasses import dataclass, field
from typing import Dict, FrozenSet, Iterable, List, Optional, Set, Tuple

DESUGAR_ORIGINS = frozenset({
    "Direct",
    "PostfixQuestion",
    "ForIteration",
    "TwoPhaseReceiver",
    "ShortCircuit",
    "CompoundAssign",
    "ImplicitDrop",
    "ClosureCapture",
})

DROP_POLICIES = frozenset({"Immediate", "LexicalRequired"})
STMT_KINDS = frozenset({
    "StorageLive",
    "StorageDead",
    "Init",
    "Assign",
    "Move",
    "Transfer",
    "Copy",
    "LoanBegin",
    "LoanActivate",
    "LoanEnd",
    "LoanUse",
    "Drop",
    "SetFlag",
    "SuspendPoint",
})
TERMINATOR_KINDS = frozenset({
    "Goto",
    "Branch",
    "Switch",
    "Call",
    "CheckedOp",
    "Fail",
    "Return",
    "FatalAbort",
})


@dataclass(frozen=True)
class Span:
    start: int
    end: int

    def is_valid(self) -> bool:
        return type(self.start) is int and type(self.end) is int and 0 <= self.start <= self.end


@dataclass(frozen=True)
class Place:
    root: str
    # 离线图使用已解析的普通字段身份。构图时筛除索引等其他投影。
    projections: Tuple[str, ...] = ()


@dataclass(frozen=True)
class LocalDecl:
    name: str
    ty: str
    mutability: str = "Val"  # Val | Var
    mode: str = "Own"  # Own | Borrow | Inout
    scope: int = 0
    move_only: bool = True
    drop_policy: str = "Immediate"
    is_temp: bool = False


@dataclass(frozen=True)
class GraphStmt:
    kind: str
    span: Span
    origin: str = "Direct"
    local: str = ""
    place: Optional[Place] = None
    loan: str = ""
    loan_kind: str = ""  # Shared | Exclusive | Reserved
    parent_loan: Optional[str] = None
    drop_policy: str = ""
    drop_flag: Optional[str] = None
    flag_value: Optional[bool] = None
    destination: Optional[Place] = None  # Transfer 的目标；place 是源。


@dataclass(frozen=True)
class CallBorrow:
    result_loan: str
    source_parameter: str
    argument_loans: Tuple[Tuple[str, str], ...]  # 已解析的形参到调用期 loan 映射。
    projections: Tuple[str, ...] = ()  # 已校验的被调方返回投影，按来源实参重定位。


@dataclass(frozen=True)
class BorrowReturn:
    source: str
    source_span: Span


@dataclass(frozen=True)
class GraphTerminator:
    kind: str
    span: Span
    origin: str = "Direct"
    target: Optional[str] = None
    targets: Tuple[str, ...] = ()
    normal_bb: Optional[str] = None
    failure_bb: Optional[str] = None
    reason: str = ""
    borrow_result: Optional[CallBorrow] = None
    return_place: Optional[Place] = None

    def has_stable_targets(self) -> bool:
        """两轮遍历必须看到同一组有序的块编号，不接受一次性迭代器或单个字符串。"""
        return (isinstance(self.targets, tuple) and all(isinstance(t, str) for t in self.targets)
                and all(t is None or isinstance(t, str) for t in (self.target, self.normal_bb, self.failure_bb)))

    def has_valid_edges(self) -> bool:
        """IR2 按后继遍历清理路径，先核对每类终结符的边数和用途。"""
        if self.kind in ("Call", "CheckedOp"):
            return self.normal_bb is not None and self.target is None and not self.targets
        if self.kind == "Fail":
            return self.normal_bb is None and self.target is None and not self.targets
        if self.normal_bb is not None or self.failure_bb is not None:
            return False
        if self.kind == "Goto":
            return self.target is not None and not self.targets
        if self.kind == "Branch":
            return self.target is None and len(self.targets) == 2
        if self.kind == "Switch":
            return self.target is None and bool(self.targets)
        return self.target is None and not self.targets

    def successors(self) -> Tuple[str, ...]:
        out: List[str] = []
        if self.target is not None:
            out.append(self.target)
        out.extend(self.targets)
        if self.normal_bb is not None:
            out.append(self.normal_bb)
        if self.failure_bb is not None:
            out.append(self.failure_bb)
        return tuple(out)


@dataclass(frozen=True)
class BasicBlock:
    block_id: str
    stmts: Tuple[GraphStmt, ...]
    terminator: Optional[GraphTerminator]


@dataclass(frozen=True)
class OwnershipGraph:
    name: str
    status: str  # Ok | Poisoned
    locals: Dict[str, LocalDecl]
    entry: str
    blocks: Dict[str, BasicBlock]
    borrow_return: Optional[BorrowReturn] = None

    # 宿主按已解析普通 class 类型交付字段身份及声明可变性。
    ordinary_fields: Dict[str, Dict[str, str]] = field(default_factory=dict)

    def has_borrow_return_flow(self) -> bool:
        return self.borrow_return is not None or any(
            (block.terminator is not None and block.terminator.borrow_result is not None)
            or any(stmt.kind == "LoanUse" for stmt in block.stmts)
            for block in self.blocks.values()
        )


def places_overlap(a: Place, b: Place) -> bool:
    if a.root != b.root:
        return False
    n = min(len(a.projections), len(b.projections))
    return a.projections[:n] == b.projections[:n]


def verify_structure(graph: OwnershipGraph) -> List[str]:
    """第一层：构图结构校验（IR0 §2.5 #1）。只检图结构完好性，不替代 Phase 3 所有权诊断。"""
    errors: List[str] = []
    if graph.status == "Poisoned":
        errors.append("STRUCT_POISONED: Poisoned 图禁止进入 Phase 3 或 IR4")
        return errors
    if graph.status != "Ok":
        errors.append(f"STRUCT_STATUS: 未知图状态 {graph.status}")
    if graph.entry not in graph.blocks:
        errors.append(f"STRUCT_ENTRY: 入口块 {graph.entry} 不存在")
        return errors
    if graph.borrow_return is not None:
        if graph.borrow_return.source not in graph.locals or not graph.borrow_return.source_span.is_valid():
            errors.append("STRUCT_RETURN_ORIGIN: 借用返回声明的来源局部或 Span 无效")

    if not isinstance(graph.ordinary_fields, dict) or any(
        not isinstance(owner, str) or not owner or not isinstance(fields, dict)
        or any(not isinstance(name, str) or not name or mode not in ("Val", "Var")
               for name, mode in fields.items())
        for owner, fields in graph.ordinary_fields.items()
    ):
        errors.append("STRUCT_FIELD: 普通 class 字段身份或声明可变性无效")

    declared_loans: Set[str] = set()
    for bb in graph.blocks.values():
        for stmt in bb.stmts:
            if stmt.kind == "LoanBegin" and stmt.loan:
                declared_loans.add(stmt.loan)

    visited: Set[str] = set()
    queue: deque = deque([graph.entry])
    while queue:
        bb_id = queue.popleft()
        if bb_id in visited:
            continue
        visited.add(bb_id)
        bb = graph.blocks.get(bb_id)
        if bb is None:
            errors.append(f"STRUCT_BLOCK: 悬空基本块引用 {bb_id}")
            continue
        if bb.block_id != bb_id:
            errors.append(f"STRUCT_BLOCK_ID: CFG 块 {bb_id} 自报 ID {bb.block_id}")
        for idx, stmt in enumerate(bb.stmts):
            if stmt.kind not in STMT_KINDS:
                errors.append(f"STRUCT_STMT: {bb_id}[{idx}] 未知语句 {stmt.kind}")
            if not stmt.span.is_valid():
                errors.append(f"STRUCT_SPAN: {bb_id}[{idx}] 非法 Span {stmt.span}")
            if stmt.origin not in DESUGAR_ORIGINS:
                errors.append(f"STRUCT_ORIGIN: {bb_id}[{idx}] 非法 DesugarOrigin {stmt.origin}")
            if stmt.local and stmt.local not in graph.locals:
                errors.append(f"STRUCT_LOCAL: {bb_id}[{idx}] 悬空局部引用 {stmt.local}")
            if stmt.place is not None and stmt.place.root not in graph.locals:
                errors.append(f"STRUCT_LOCAL: {bb_id}[{idx}] 悬空 place 根 {stmt.place.root}")
            if stmt.destination is not None and stmt.destination.root not in graph.locals:
                errors.append(f"STRUCT_LOCAL: {bb_id}[{idx}] 悬空目标 place 根 {stmt.destination.root}")
            if stmt.kind == "Transfer":
                if stmt.place is None or stmt.destination is None or stmt.place.root == stmt.destination.root:
                    errors.append(f"STRUCT_TRANSFER: {bb_id}[{idx}] Transfer 须有不同根的源与目标 place")
                if (stmt.local or stmt.loan or stmt.loan_kind or stmt.parent_loan is not None
                        or stmt.drop_policy or stmt.drop_flag is not None or stmt.flag_value is not None):
                    errors.append(f"STRUCT_TRANSFER: {bb_id}[{idx}] Transfer 含无关操作数")
            elif stmt.destination is not None:
                errors.append(f"STRUCT_TRANSFER: {bb_id}[{idx}] 只有 Transfer 可有目标 place")
            if stmt.kind == "Drop" and stmt.drop_policy not in DROP_POLICIES:
                errors.append(f"STRUCT_DROP_POLICY: {bb_id}[{idx}] 非法析构策略 {stmt.drop_policy}")
            if stmt.kind == "LoanBegin":
                if stmt.place is None:
                    errors.append(f"STRUCT_LOAN: {bb_id}[{idx}] LoanBegin 缺少被借用的 place")
                else:
                    path = stmt.place.projections
                    if not isinstance(path, tuple) or not all(isinstance(name, str) and name for name in path):
                        errors.append(f"STRUCT_FIELD: {bb_id}[{idx}] LoanBegin 字段路径形状无效")
                    elif path and stmt.place.root in graph.locals and not isinstance(graph.locals[stmt.place.root].ty, str):
                        errors.append(f"STRUCT_FIELD: {bb_id}[{idx}] 字段根类型身份无效")
                if not stmt.loan:
                    errors.append(f"STRUCT_LOAN: {bb_id}[{idx}] LoanBegin 缺少 loan ID")
                if stmt.parent_loan is not None:
                    if stmt.parent_loan == stmt.loan or stmt.parent_loan not in declared_loans:
                        errors.append(f"STRUCT_LOAN: {bb_id}[{idx}] 非法 parent_loan {stmt.parent_loan}")
            elif stmt.kind in ("LoanActivate", "LoanEnd", "LoanUse"):
                if not stmt.loan or stmt.loan not in declared_loans:
                    errors.append(f"STRUCT_LOAN: {bb_id}[{idx}] {stmt.kind} 引用未声明的 loan {stmt.loan}")

        term = bb.terminator
        if term is None:
            errors.append(f"STRUCT_TERM: 可达块 {bb_id} 缺少终结符")
            continue
        if not term.has_stable_targets():
            errors.append(f"STRUCT_EDGE: {bb_id} 后继必须是稳定的块编号")
            continue
        if term.kind not in TERMINATOR_KINDS:
            errors.append(f"STRUCT_TERM: {bb_id} 未知终结符 {term.kind}")
        elif not term.has_valid_edges():
            code = "STRUCT_FATAL_ABORT" if term.kind == "FatalAbort" else "STRUCT_EDGE"
            errors.append(f"{code}: {bb_id} {term.kind} 后继边形状无效")
        if not term.span.is_valid():
            errors.append(f"STRUCT_SPAN: {bb_id} 终结符含非法 Span {term.span}")
        if term.origin not in DESUGAR_ORIGINS:
            errors.append(f"STRUCT_ORIGIN: {bb_id} 终结符含非法 DesugarOrigin {term.origin}")
        if term.return_place is not None:
            if term.kind != "Return" or graph.borrow_return is None or term.return_place.root not in graph.locals:
                errors.append(f"STRUCT_RETURN_ORIGIN: {bb_id} 返回 Place、终结符或来源声明不匹配")
        elif term.kind == "Return" and graph.borrow_return is not None:
            errors.append(f"STRUCT_RETURN_ORIGIN: {bb_id} 普通返回缺少借用结果 Place")
        if term.borrow_result is not None:
            call = term.borrow_result
            args = dict(call.argument_loans)
            if (term.kind != "Call" or len(args) != len(call.argument_loans) or call.source_parameter not in args
                    or len(set(args.values())) != len(args) or not set(args.values()) <= declared_loans
                    or call.result_loan in args.values() or call.result_loan not in declared_loans):
                errors.append(f"STRUCT_CALL_ORIGIN: {bb_id} 借用结果的调用或 loan 引用无效")
        for succ in term.successors():
            if succ not in graph.blocks:
                errors.append(f"STRUCT_BLOCK: {bb_id} 终结符指向不存在的块 {succ}")
            elif succ not in visited:
                queue.append(succ)

    return errors


def verify_ir2_invariants(graph: OwnershipGraph) -> List[str]:
    """校验 IR2 不变量；结构损坏时仅返回以 STRUCT_ 开头的错误。"""
    struct_errs = verify_structure(graph)
    if struct_errs:
        return struct_errs
    if any(stmt.kind == "Transfer" for block in graph.blocks.values() for stmt in block.stmts):
        return ["IR2_UNSUPPORTED_TRANSFER: 旧析构校验器尚不支持 Transfer"]
    if graph.has_borrow_return_flow():
        return ["IR2_UNSUPPORTED_BORROW_RETURN: 旧析构校验器尚不支持借用结果传播"]

    violations: List[str] = []
    init_own = tuple(
        (name, "Live" if decl.mode == "Own" and decl.scope == 0 and decl.is_temp is False and False else "Uninit")
        for name, decl in sorted(graph.locals.items())
    )
    # 所有局部默认从 Uninit 开始，由 Init / 参数入口初始化
    start_state = (
        graph.entry,
        tuple((name, "Uninit") for name in sorted(graph.locals)),
        tuple(),  # active_loans: ((loan_id, kind, place, parent_loan),)
        tuple(),  # drop_flags: ((flag_name, bool),)
    )

    seen: Set[Tuple] = set()
    stack: List[Tuple] = [start_state]

    def active_conflicts(
        loans_map: Dict[str, Tuple[str, Place, Optional[str]]],
        target: Place,
        need_excl: bool,
        through_parent: Optional[str] = None,
        activating: Optional[str] = None,
    ) -> Optional[str]:
        for lid, (lkind, lplace, _) in sorted(loans_map.items()):
            # 激活排除自身；重借只能沿父 loan 已具备的权限访问。
            if lid == activating or (lid == through_parent and (not need_excl or lkind == "Exclusive")):
                continue
            if not places_overlap(target, lplace):
                continue
            if need_excl or lkind == "Exclusive":
                return lid
        return None

    while stack:
        state = stack.pop()
        if state in seen:
            continue
        seen.add(state)
        bb_id, own_tuple, loans_tuple, flags_tuple = state
        own = dict(own_tuple)
        loans: Dict[str, Tuple[str, Place, Optional[str]]] = {
            lid: (lkind, lplace, parent) for lid, lkind, lplace, parent in loans_tuple
        }
        flags = dict(flags_tuple)
        bb = graph.blocks[bb_id]

        aborted_path = False
        for stmt in bb.stmts:
            if stmt.kind == "Init" and stmt.place is not None:
                root = stmt.place.root
                conflict = active_conflicts(loans, stmt.place, need_excl=True)
                if conflict is not None:
                    violations.append(f"INIT_WHILE_BORROWED: {bb_id} Init {root} 与活跃 loan {conflict} 冲突")
                if own.get(root) == "Live" and graph.locals[root].move_only:
                    violations.append(f"OVERWRITE_WITHOUT_DROP: {bb_id} Init 覆盖仍存活的 {root}")
                own[root] = "Live"
            elif stmt.kind == "Assign" and stmt.place is not None:
                root = stmt.place.root
                conflict = active_conflicts(loans, stmt.place, need_excl=True)
                if conflict is not None:
                    violations.append(f"ASSIGN_WHILE_BORROWED: {bb_id} 写 {root} 与活跃 loan {conflict} 冲突")
                if not stmt.place.projections and own.get(root) == "Live" and graph.locals[root].move_only:
                    violations.append(f"OVERWRITE_WITHOUT_DROP: {bb_id} Assign 覆盖未先析构的 {root}")
                own[root] = "Live"
            elif stmt.kind == "Move" and stmt.place is not None:
                root = stmt.place.root
                if own.get(root) != "Live":
                    violations.append(f"USE_AFTER_MOVE: {bb_id} Move 非存活局部 {root}（状态={own.get(root)}）")
                conflict = active_conflicts(loans, stmt.place, need_excl=True)
                if conflict is not None:
                    violations.append(f"MOVE_WHILE_BORROWED: {bb_id} Move {root} 与活跃 loan {conflict} 冲突")
                own[root] = "Moved"
            elif stmt.kind == "Copy" and stmt.place is not None:
                root = stmt.place.root
                if own.get(root) != "Live":
                    violations.append(f"USE_AFTER_MOVE: {bb_id} Copy 非存活局部 {root}（状态={own.get(root)}）")
                conflict = active_conflicts(loans, stmt.place, need_excl=False)
                if conflict is not None:
                    violations.append(f"COPY_WHILE_EXCL_BORROWED: {bb_id} Copy {root} 与独占 loan {conflict} 冲突")
            elif stmt.kind == "LoanBegin" and stmt.place is not None:
                if stmt.loan in loans:
                    violations.append(f"LOAN_BEGIN_ACTIVE: {bb_id} 重复开启活跃 loan {stmt.loan}")
                    continue
                if stmt.parent_loan is not None:
                    parent = loans.get(stmt.parent_loan)
                    if parent is None:
                        violations.append(f"LOAN_PARENT_MISSING: {bb_id} 重借 {stmt.loan} 的父 loan {stmt.parent_loan} 未开启")
                        continue
                    parent_place = parent[1]
                    if (not places_overlap(parent_place, stmt.place)
                            or len(parent_place.projections) > len(stmt.place.projections)):
                        violations.append(f"LOAN_PARENT_PLACE: {bb_id} 重借 {stmt.loan} 超出父 loan {stmt.parent_loan} 的位置")
                        continue
                need_excl = stmt.loan_kind in ("Exclusive", "Reserved")
                conflict = active_conflicts(loans, stmt.place, need_excl=need_excl, through_parent=stmt.parent_loan)
                if conflict is not None:
                    violations.append(f"LOAN_CONFLICT: {bb_id} {stmt.loan}({stmt.loan_kind}) 与活跃 loan {conflict} 冲突")
                loans[stmt.loan] = (stmt.loan_kind, stmt.place, stmt.parent_loan)
            elif stmt.kind == "LoanActivate":
                if stmt.loan not in loans:
                    violations.append(f"LOAN_ACTIVATE_MISSING: {bb_id} 激活不存在的 loan {stmt.loan}")
                else:
                    lkind, lplace, parent = loans[stmt.loan]
                    if lkind != "Reserved":
                        violations.append(f"LOAN_ACTIVATE_KIND: {bb_id} 激活 {stmt.loan} 时状态为 {lkind}")
                        continue
                    conflict = active_conflicts(loans, lplace, need_excl=True, through_parent=parent, activating=stmt.loan)
                    if conflict is not None:
                        violations.append(
                            f"TWO_PHASE_ACTIVATE_CONFLICT: {bb_id} 激活 {stmt.loan} 与存活 loan {conflict} 冲突"
                        )
                    loans[stmt.loan] = ("Exclusive", lplace, parent)
            elif stmt.kind == "LoanEnd":
                current = loans.get(stmt.loan)
                if current is None:
                    violations.append(f"LOAN_END_MISSING: {bb_id} 结束未开启的 loan {stmt.loan}")
                elif current[0] == "Reserved":
                    violations.append(f"LOAN_END_RESERVED: {bb_id} 在激活前结束预留 loan {stmt.loan}")
                elif any(parent == stmt.loan for _, _, parent in loans.values()):
                    violations.append(f"LOAN_END_WITH_CHILD: {bb_id} 结束 {stmt.loan} 时仍有活跃子 loan")
                else:
                    del loans[stmt.loan]
            elif stmt.kind == "SetFlag" and stmt.drop_flag is not None and stmt.flag_value is not None:
                flags[stmt.drop_flag] = stmt.flag_value
            elif stmt.kind == "Drop" and stmt.place is not None:
                if stmt.drop_flag is not None and not flags.get(stmt.drop_flag, False):
                    continue
                root = stmt.place.root
                cur = own.get(root)
                if cur in ("Dropped", "Moved"):
                    violations.append(f"DOUBLE_DROP: {bb_id} 对状态为 {cur} 的 {root} 执行重复析构")
                elif cur == "Uninit":
                    violations.append(f"DROP_UNINIT: {bb_id} 析构未初始化的 {root}")
                conflict = active_conflicts(loans, stmt.place, need_excl=True)
                if conflict is not None:
                    violations.append(f"DROP_WHILE_BORROWED: {bb_id} 析构 {root} 时仍有活跃 loan {conflict}")
                own[root] = "Dropped"

        if aborted_path:
            continue
        term = bb.terminator
        assert term is not None
        if term.kind == "Return":
            for name, decl in sorted(graph.locals.items()):
                if decl.move_only and own.get(name) == "Live":
                    violations.append(f"LEAK_ON_RETURN: {bb_id} 返回时 MoveOnly 局部 {name} 未消费也未析构")
        elif term.kind == "FatalAbort":
            # U0 FS6 / FS7 / FFI5：致命终止直接结束进程，不要求执行待运行析构
            continue
        else:
            next_own = tuple(sorted(own.items()))
            next_loans = tuple(sorted((lid, info[0], info[1], info[2]) for lid, info in loans.items()))
            next_flags = tuple(sorted(flags.items()))
            for succ in term.successors():
                stack.append((succ, next_own, next_loans, next_flags))

    return sorted(set(violations))


# ---- IR0 §2.5 #3：影子差分门槛（生产检查器 vs 图参考检查器）

DIFF_CATEGORIES = frozenset({
    "ProdBug",
    "GraphBuilderBug",
    "SpecAmbiguity",
    "ApprovedRelaxation",
})


@dataclass(frozen=True)
class DiagnosticOutcome:
    case_id: str
    accepted: bool
    codes: Tuple[str, ...] = ()
    primary_span: Optional[Span] = None

    def has_required_diagnostic(self) -> bool:
        return self.accepted or (bool(self.codes) and all(code.strip() for code in self.codes)
                                 and self.primary_span is not None and self.primary_span.is_valid())


@dataclass(frozen=True)
class ShadowDiffReport:
    total: int
    matched: int
    unexplained: Tuple[str, ...]
    categorized: Tuple[Tuple[str, str], ...]
    not_compared: Tuple[str, ...] = ()
    unexpected: Tuple[str, ...] = ()
    approved: Tuple[Tuple[str, str], ...] = ()
    scope_declared: bool = False

    @property
    def passes_differential_gate(self) -> bool:
        return (self.scope_declared and self.total > 0 and not self.not_compared and not self.unexpected
                and not self.unexplained and len(self.categorized) == len(self.approved))


def evaluate_shadow_diff(
    prod: Dict[str, DiagnosticOutcome],
    graph: Dict[str, DiagnosticOutcome],
    classifications: Optional[Dict[str, str]] = None,
    *,
    expected_cases: Optional[Iterable[str]] = None,
    approval_refs: Optional[Dict[str, str]] = None,
) -> ShadowDiffReport:
    """比较已执行的结果并保留归因。差分门禁需要声明分母和具体差异的批准引用。"""
    classifications = classifications or {}
    approval_refs = approval_refs or {}
    observed = set(prod) | set(graph)
    expected = set(expected_cases) if expected_cases is not None else observed
    all_ids = sorted(observed | expected)
    matched = 0
    unexplained: List[str] = []
    categorized: List[Tuple[str, str]] = []
    not_compared: List[str] = []
    approved: List[Tuple[str, str]] = []
    for cid in all_ids:
        p = prod.get(cid)
        g = graph.get(cid)
        if not all(outcome is not None and outcome.case_id == cid
                   and (expected_cases is None or outcome.has_required_diagnostic())
                   for outcome in (p, g)):
            not_compared.append(cid)
            continue
        if p == g:
            matched += 1
            continue
        cat = classifications.get(cid)
        if cat in DIFF_CATEGORIES:
            categorized.append((cid, cat))
            approval = approval_refs.get(cid, "").strip()
            if cat == "ApprovedRelaxation" and approval:
                approved.append((cid, approval))
        else:
            unexplained.append(cid)
    return ShadowDiffReport(
        total=len(all_ids),
        matched=matched,
        unexplained=tuple(unexplained),
        categorized=tuple(categorized),
        not_compared=tuple(not_compared),
        unexpected=tuple(sorted(observed - expected)),
        approved=tuple(approved),
        scope_declared=expected_cases is not None,
    )
