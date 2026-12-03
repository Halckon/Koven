"""把 Rust 测试传来的已解析图投影到 Python 整值切片，输出公开判定与诊断。"""

import json
import sys

from scripts.loan_kernel import ir0_graph as g, ir1_cleanup, ir1_ownership


def replay(fixture, query):
    locals_by_name = {}
    for index, (ty, mutable) in enumerate(fixture["locals"]):
        name = str(index)
        capability = fixture["types"][ty]
        move_only, drop_policy = {
            "LexicalResource": (True, "LexicalRequired"),
            "PureMoveOnly": (True, "Immediate"),
            "Copyable": (False, "Immediate"),
        }[capability]
        locals_by_name[name] = g.LocalDecl(name, str(ty), mutability="Var" if mutable else "Val",
                                            move_only=move_only, drop_policy=drop_policy)

    blocks = {}
    for index, (statements, edge) in enumerate(fixture["blocks"]):
        ops = []
        name = str(index)
        # 调用块和 loan 的编号取自原图中的语句位置，跳过计划插入的动作。
        pos = 0
        for start, end, kind, source, *destination in statements:
            if query == "flag-plan" and kind == "MoveRhs":
                # 同一赋值的 RHS 先移交，后续 Assign 才推进原语句编号。
                ops.append(g.GraphStmt("Move", g.Span(start, end), place=g.Place(str(source))))
                continue
            if query == "flag-plan" and kind in ("SetFlag", "Drop"):
                value, = destination
                owner, span = str(source), g.Span(start, end)
                flag = f"owner/{owner}"
                if kind == "SetFlag":
                    ops.append(g.GraphStmt(kind, span, origin="ImplicitDrop",
                                           drop_flag=flag, flag_value=value))
                else:
                    ops.append(g.GraphStmt(kind, span, origin="ImplicitDrop", place=g.Place(owner),
                                           drop_policy=locals_by_name[owner].drop_policy,
                                           drop_flag=flag if value else None))
                continue
            if kind == "CallUnit":
                operands, = destination
                continuation = f"{index}/after/{pos}"
                ends = []
                for i, ((local, lo, hi), mode) in enumerate(zip(operands, fixture["callees"][source])):
                    span, place = g.Span(lo, hi), g.Place(str(local))
                    if mode == "Own":
                        ops.append(g.GraphStmt("Move", span, place=place))
                    else:
                        loan = f"{index}/{pos}/{i}"
                        kind_ = {"Shared": "Shared", "Inout": "Exclusive"}[mode]
                        ops.append(g.GraphStmt("LoanBegin", span, place=place, loan=loan, loan_kind=kind_))
                        ends.append(g.GraphStmt("LoanEnd", g.Span(end, end), loan=loan))
                blocks[name] = g.BasicBlock(name, tuple(ops), g.GraphTerminator(
                    "Call", g.Span(start, end), normal_bb=continuation))
                name, ops = continuation, ends
            else:
                ops.append(g.GraphStmt(kind, g.Span(start, end), place=g.Place(str(source)),
                                       destination=g.Place(str(destination[0])) if destination else None))
            pos += 1
        start, end, kind, *targets = edge
        term = g.GraphTerminator(kind, g.Span(start, end),
                                 target=str(targets[0]) if kind == "Goto" else None,
                                 targets=tuple(map(str, targets)) if kind == "Branch" else ())
        blocks[name] = g.BasicBlock(name, tuple(ops), term)

    graph = g.OwnershipGraph("replay", "Ok", locals_by_name, str(fixture["entry"]), blocks)
    if query == "flag-plan":
        return "\n".join(g.verify_ir2_invariants(graph)) or "accept"
    if query == "cleanup":
        # 对齐 Rust 全路径 plan 的预算；指定路径重放另有入口。
        result = ir1_cleanup.plan_cleanup(graph, max_path_prefixes=4096)
        if result.verdict != "accept":
            return f"{result.verdict} {result.code}"
        return "\n".join(sorted(f"{'/'.join(a.path)} {a.owner} {a.resource.block}/{a.resource.init_index}"
                                for a in result.actions))
    assert query == "ownership", query
    result = ir1_ownership.analyze(graph)
    if result.verdict == "reject":
        # Rust 对外只返回一个拒绝；两边使用相同的源码区间和声明编号顺序。
        def diagnostic_order(d):
            conflict = (d.conflict_span.start, d.conflict_span.end) if d.conflict_span else ()
            return d.span.start, d.span.end, int(d.local), d.code, conflict

        diagnostic = min(result.diagnostics, key=diagnostic_order)
        span, conflict = diagnostic.span, diagnostic.conflict_span
        conflict_range = f"{conflict.start}..{conflict.end}" if conflict else "none"
        return f"reject {diagnostic.code} {diagnostic.local} {span.start}..{span.end} {conflict_range}"
    return result.verdict


if __name__ == "__main__":
    print(replay(json.load(sys.stdin), sys.argv[1]))
