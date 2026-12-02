"""为整值图中唯一的 MOVE_UNAVAILABLE 查询先前成功的消费位置。"""

from __future__ import annotations

from collections import deque
from enum import Enum, auto

from . import ir0_graph, ir1_ownership


class _Value(Enum):
    AVAILABLE = auto()
    NO_UNIQUE_PRIOR = auto()  # 未初始化，或不可用路径来自多个消费点。


def unique_prior_move(graph: ir0_graph.OwnershipGraph) -> ir0_graph.Span | None:
    """仅当所有到达失败的合法前缀都指向同一个 Move/Transfer 时返回其 Span。"""
    result = ir1_ownership.analyze(graph, require_empty_init=True)
    if result.verdict != "reject" or len(result.diagnostics) != 1:
        return None
    diagnostic = result.diagnostics[0]
    if diagnostic.code != "MOVE_UNAVAILABLE":
        return None

    blocks = ir1_ownership._reachable_blocks(graph)
    for block in blocks.values():
        if block.terminator.kind not in ("Branch", "Goto", "Return") or any(
            stmt.kind not in ("StorageLive", "StorageDead", "Init", "Move", "Transfer")
            for stmt in block.stmts
        ):
            return None

    # 每个块只处理该根的可用、已消费（一个站点）以及缺少唯一来源三种入口。
    entries = {}
    pending = deque([(graph.entry, _Value.NO_UNIQUE_PRIOR)])
    witness = None
    while pending:
        name, value = pending.popleft()
        seen = entries.setdefault(name, set())
        if value in seen:
            continue
        if value is not _Value.AVAILABLE:
            if _Value.NO_UNIQUE_PRIOR in seen:
                continue
            if seen - {_Value.AVAILABLE}:
                value = _Value.NO_UNIQUE_PRIOR
        seen.add(value)

        block = blocks[name]
        for index, stmt in enumerate(block.stmts):
            if stmt.kind in ("StorageLive", "StorageDead"):
                if stmt.local == diagnostic.local:
                    value = _Value.NO_UNIQUE_PRIOR
                continue
            if stmt.kind == "Transfer" and stmt.destination.root == diagnostic.local:
                # 单一诊断属于查询根；从另一根转入的 Transfer 已通过同次源可用性检查。
                value = _Value.AVAILABLE
            elif stmt.place.root == diagnostic.local:
                if stmt.kind == "Init":
                    value = _Value.AVAILABLE
                elif value is _Value.AVAILABLE:
                    value = (name, index)
                else:
                    if (stmt.span != diagnostic.span or value is _Value.NO_UNIQUE_PRIOR
                            or (witness is not None and witness != value)):
                        return None
                    witness = value
                    break  # 失败后的后继不能为当前或下一轮失败提供来源。
        else:
            pending.extend((successor, value) for successor in block.terminator.successors())

    if witness is None:
        return None
    name, index = witness
    return blocks[name].stmts[index].span
