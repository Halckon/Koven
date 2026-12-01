"""离线重放一条明确给出的有限循环路径，资源身份以每次 Init 的实际出现区分。"""

from __future__ import annotations

from collections import Counter
from dataclasses import dataclass, replace

from scripts.loan_kernel import ir0_graph as G, ir1_cleanup, ir1_ownership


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
    """先检查原 CFG，再把选定的入口至 Return 路径展成直线，复用已有清理器。"""
    ownership = ir1_ownership.analyze(graph)
    if ownership.verdict != "accept":
        return Replay(ownership.verdict, detail=ownership.detail or str(ownership.diagnostics))
    if not path or path[0] != graph.entry:
        return Replay("invalid-path", detail="轨迹必须从图入口开始")
    if any(local.drop_policy != "LexicalRequired" or not local.scope for local in graph.locals.values()):
        return Replay("unsupported", detail="仅重放有显式存储寿命的词法析构资源")

    linear = {}
    visits = Counter()
    occurrence = []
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
            term = G.GraphTerminator("Goto", term.span, target=str(step + 1))
        elif term.kind != "Return":
            return Replay("invalid-path", detail=f"{name}: 轨迹未抵达 Return")
        visits[name] += 1
        occurrence.append(visits[name])
        linear[str(step)] = replace(block, block_id=str(step), terminator=term)

    result = ir1_cleanup.plan_cleanup(replace(graph, entry="0", blocks=linear))
    if result.verdict != "accept":
        return Replay(result.verdict, detail=result.detail)

    # 一个基本块每次访问时恰好执行其中每条语句一次，故该次访问也是该 Init 的出现序号。
    drops = []
    for action in result.actions:
        init_step = int(action.resource.block)
        resource = Resource(path[init_step], action.resource.init_index, occurrence[init_step])
        drops.append(Drop(int(action.path[-1]), action.statement_index, action.owner, resource))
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
