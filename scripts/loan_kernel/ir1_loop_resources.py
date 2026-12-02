"""离线重放一条明确给出的有限循环路径，资源身份以每次 Init 的实际出现区分。"""

from __future__ import annotations

from collections import Counter
from dataclasses import dataclass

from scripts.loan_kernel import ir0_graph as G, ir1_ownership


@dataclass(frozen=True)
class Resource:
    block: str
    init_index: int
    occurrence: int


@dataclass(frozen=True)
class Drop:
    step: int
    statement_index: int
    owner: str
    resource: Resource


@dataclass(frozen=True)
class Replay:
    verdict: str
    drops: tuple[Drop, ...] = ()
    detail: str = ""


def replay(graph: G.OwnershipGraph, path: tuple[str, ...], candidate: tuple[Drop, ...] | None = None) -> Replay:
    """先核对整图和完整路径，再沿选定的路径追踪各槽持有的动态实例。"""
    ownership = ir1_ownership.analyze(graph)
    if ownership.verdict != "accept":
        return Replay(ownership.verdict, detail=ownership.detail or str(ownership.diagnostics))
    if not path or path[0] != graph.entry:
        return Replay("invalid-path", detail="轨迹必须从图入口开始")
    if any(local.drop_policy != "LexicalRequired" or not local.scope for local in graph.locals.values()):
        return Replay("unsupported", detail="仅重放有显式存储寿命的词法析构资源")

    for step, name in enumerate(path):
        block = graph.blocks[name]
        term = block.terminator
        if term.kind not in ("Branch", "Goto", "Return") or any(
            stmt.kind not in ("StorageLive", "Init", "Transfer", "StorageDead") for stmt in block.stmts
        ):
            return Replay("unsupported", detail=f"{name}: 超出局部整值资源重放范围")
        if step + 1 < len(path):
            if path[step + 1] not in term.successors():
                return Replay("invalid-path", detail=f"{name}: 未连接下一步 {path[step + 1]}")
        elif term.kind != "Return":
            return Replay("invalid-path", detail=f"{name}: 轨迹未抵达 Return")

    visits = Counter()
    owners: dict[str, Resource] = {}
    drops = []
    for step, name in enumerate(path):
        visits[name] += 1
        for index, stmt in enumerate(graph.blocks[name].stmts):
            if stmt.kind == "Init":
                root = stmt.place.root
                if root in owners:
                    return Replay("invalid-graph", detail=f"Init 覆盖了 {root} 的现有资源")
                owners[root] = Resource(name, index, visits[name])
            elif stmt.kind == "Transfer":
                root = stmt.place.root
                resource = owners.pop(root, None)
                if resource is None:
                    return Replay("invalid-graph", detail=f"{root} 没有可转移的资源")
                owners[stmt.destination.root] = resource
            elif stmt.kind == "StorageDead":
                resource = owners.pop(stmt.local, None)
                if resource is not None:
                    drops.append(Drop(step, index, stmt.local, resource))
    expected = tuple(drops)
    if candidate is not None:
        if candidate != expected:
            return Replay("invalid-plan", detail=f"本路径需要 {expected!r}，收到 {candidate!r}")
        # 相等的数值也必须具有事件位置及动态轮次规定的整数类型。
        for drop in candidate:
            coordinates = (drop.step, drop.statement_index, drop.resource.init_index, drop.resource.occurrence)
            if any(type(value) is not int for value in coordinates):
                return Replay("invalid-plan", detail="步骤、语句、初始化位置及轮次必须是整数")
    return Replay("accept", expected)
