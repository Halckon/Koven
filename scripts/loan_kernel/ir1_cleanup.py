"""离线核对无环所有权图在正常边界的清理归属与次数。"""

from __future__ import annotations

from collections import defaultdict
from dataclasses import dataclass
from graphlib import CycleError, TopologicalSorter

from scripts.loan_kernel import ir0_graph, ir1_ownership


@dataclass(frozen=True)
class ResourceId:
    block: str
    init_index: int


@dataclass(frozen=True)
class CleanupAction:
    path: tuple[str, ...]
    statement_index: int
    owner: str
    resource: ResourceId


@dataclass(frozen=True)
class CleanupResult:
    verdict: str
    actions: tuple[CleanupAction, ...] = ()
    code: str = ""
    detail: str = ""


def _reachable_dag(
    graph: ir0_graph.OwnershipGraph, max_path_prefixes: int | None,
) -> dict[str, ir0_graph.BasicBlock] | CleanupResult:
    ownership = ir1_ownership.analyze(graph)
    if ownership.verdict != "accept":
        detail = ownership.detail or "所有权分析拒绝了输入图"
        code = "OWNERSHIP_REJECT" if ownership.verdict == "reject" else "OWNERSHIP_INPUT"
        if ownership.structure_code == "STRUCT_BLOCK_ID":
            code = "BLOCK_ID_MISMATCH"
        return CleanupResult(ownership.verdict, code=code, detail=detail)

    blocks = {}
    pending = [graph.entry]
    sorter = TopologicalSorter()
    allowed = ("Init", "Move", "Transfer", "StorageLive", "StorageDead")
    while pending:
        name = pending.pop()
        if name in blocks:
            continue
        block = blocks[name] = graph.blocks[name]
        if block.terminator.kind not in ("Goto", "Branch", "Return"):
            return CleanupResult("unsupported", code="UNSUPPORTED_TERMINATOR", detail=block.terminator.kind)
        for stmt in block.stmts:
            if stmt.kind not in allowed:
                return CleanupResult("unsupported", code="UNSUPPORTED_STATEMENT", detail=stmt.kind)
        sorter.add(name)
        for successor in block.terminator.successors():
            sorter.add(successor, name)
            pending.append(successor)
    try:
        sorter.prepare()
    except CycleError:
        return CleanupResult("unsupported", code="CYCLIC_GRAPH", detail="回边需要区分各轮 Init 的动态身份")
    if max_path_prefixes is not None:
        # 每个前驱传递到此块的前缀数，按入口到出口的拓扑顺序扣费。
        remaining = max_path_prefixes
        counts = {graph.entry: 1}
        while sorter.is_active():
            ready = sorter.get_ready()
            for name in ready:
                prefixes = counts.pop(name)
                remaining -= prefixes
                if remaining < 0:
                    # 普通所有权和 DAG 切片已通过，只需补查逐路径重放本会发现的 Init 覆盖。
                    strict = ir1_ownership.analyze(graph, require_empty_init=True)
                    if strict.verdict == "invalid-graph":
                        return CleanupResult("invalid-graph", code="INIT_OVERWRITE", detail=strict.detail)
                    return CleanupResult("unsupported", code="PATH_PREFIX_BUDGET",
                                         detail=f"可达路径前缀超过 {max_path_prefixes}")
                for successor in dict.fromkeys(blocks[name].terminator.successors()):
                    counts[successor] = counts.get(successor, 0) + prefixes
            sorter.done(*ready)
    return blocks


def _at_boundary(
    path: tuple[str, ...], index: int, permitted: set[str], owners: dict[str, ResourceId],
    cleaned: set[ResourceId], plan: list[CleanupAction],
    candidate: dict[tuple[tuple[str, ...], int], list[CleanupAction]] | None,
) -> CleanupResult | None:
    if candidate is None:
        actions = [CleanupAction(path, index, owner, owners[owner]) for owner in sorted(permitted & owners.keys())]
        plan.extend(actions)
    else:
        actions = candidate.pop((path, index), [])

    # 候选动作实际消费当前 owner；资源 ID 持续跨越 Transfer 与更早的清理边界。
    for action in actions:
        if action.resource in cleaned:
            return CleanupResult("invalid-plan", code="DOUBLE_CLEANUP", detail=f"{action.resource} 已清理")
        if action.owner not in permitted or owners.get(action.owner) != action.resource:
            return CleanupResult("invalid-plan", code="WRONG_OWNER",
                                 detail=f"{path[-1]}[{index}] {action.owner} 不持有本边界可清理的 {action.resource}")
        del owners[action.owner]
        cleaned.add(action.resource)

    remaining = permitted & owners.keys()
    if remaining:
        return CleanupResult("invalid-plan", code="MISSING_CLEANUP", detail=f"{path[-1]}[{index}] {min(remaining)} 未清理")
    return None


def _walk(
    graph: ir0_graph.OwnershipGraph, actions: tuple[CleanupAction, ...] | None, *, max_path_prefixes: int | None = None,
) -> CleanupResult:
    blocks = _reachable_dag(graph, max_path_prefixes)
    if isinstance(blocks, CleanupResult):
        return blocks
    candidate = None
    if actions is not None:
        actions = tuple(actions)
        candidate = defaultdict(list)
        for action in actions:
            candidate[(action.path, action.statement_index)].append(action)

    plan: list[CleanupAction] = []
    pending: list[tuple[list[str], dict[str, ResourceId], set[ResourceId]]] = [([graph.entry], {}, set())]
    while pending:
        path, owners, cleaned = pending.pop()
        block = blocks[path[-1]]
        boundary_path = None
        for index, stmt in enumerate(block.stmts):
            if stmt.kind == "StorageDead":
                if boundary_path is None:
                    boundary_path = tuple(path)
                error = _at_boundary(boundary_path, index, {stmt.local}, owners, cleaned, plan, candidate)
                if error is not None:
                    return error
            elif stmt.kind == "Init":
                root = stmt.place.root
                if root in owners:
                    return CleanupResult("invalid-graph", code="INIT_OVERWRITE", detail=f"Init 覆盖了 {root} 的现有资源")
                owners[root] = ResourceId(path[-1], index)
            elif stmt.kind in ("Move", "Transfer"):
                root = stmt.place.root
                resource = owners.pop(root, None)
                if resource is None:
                    return CleanupResult("invalid-graph", code="NO_RESOURCE", detail=f"{root} 没有可转移的资源")
                if stmt.kind == "Transfer":
                    owners[stmt.destination.root] = resource

        if block.terminator.kind == "Return":
            error = _at_boundary(boundary_path or tuple(path), len(block.stmts), set(owners), owners, cleaned, plan, candidate)
            if error is not None:
                return error
        successors = tuple(dict.fromkeys(block.terminator.successors()))
        if successors:
            # 首条边接管当前路径和资源状态，只有待另行访问的分支需要快照。
            for sibling in reversed(successors[1:]):
                pending.append((path + [sibling], owners.copy(), cleaned.copy()))
            path.append(successors[0])
            pending.append((path, owners, cleaned))

    if candidate:
        return CleanupResult("invalid-plan", code="UNKNOWN_BOUNDARY", detail="候选动作不对应可达清理边界")
    return CleanupResult("accept", tuple(plan if actions is None else actions))


def plan_cleanup(graph: ir0_graph.OwnershipGraph, *, max_path_prefixes: int | None = None) -> CleanupResult:
    """枚举路径上的 StorageDead/Return 清理义务，动作顺序只用于确定性展示。"""
    return _walk(graph, actions=None, max_path_prefixes=max_path_prefixes)


def verify_cleanup(graph: ir0_graph.OwnershipGraph, actions: tuple[CleanupAction, ...]) -> CleanupResult:
    """执行候选清理动作并检查资源归属与清理次数。"""
    result = _walk(graph, actions)
    if result.verdict == "accept":
        # 位置信息可能以数值相等命中边界和资源。先保留错图、错 owner、重复动作等既有诊断。
        for action in result.actions:
            if type(action.statement_index) is not int or type(action.resource.init_index) is not int:
                return CleanupResult("invalid-plan", code="INVALID_COORDINATE",
                                     detail="清理边界与初始化位置必须是整数")
    return result
