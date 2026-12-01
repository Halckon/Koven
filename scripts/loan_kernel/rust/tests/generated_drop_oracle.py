"""观察 atJoin 实际生成的 IR2 在两个正常返回路径上的守卫与析构顺序。"""

from scripts.loan_kernel import ir1_ir2_lowering as lowering


def _normal_arm(graph, arm):
    block_id = graph.entry
    visited = set()
    branched = False
    calls = []
    flags, flag_owners = {}, {}
    guards, drops = [], []
    while block_id not in visited:
        visited.add(block_id)
        block = graph.blocks[block_id]
        term = block.terminator
        for index, stmt in enumerate(block.stmts):
            if stmt.kind == "SetFlag":
                flag = stmt.drop_flag
                assert flag is not None and isinstance(stmt.flag_value, bool), stmt
                # 此样例在每个 Init 之后写入持有标志；flag 的名字不携带 owner 身份。
                if index and block.stmts[index - 1].kind == "Init":
                    owner = block.stmts[index - 1].place.root
                    assert flag not in flag_owners or flag_owners[flag] == owner, f"{flag} 被两个 owner 共用"
                    flag_owners[flag] = owner
                assert flag in flag_owners, f"找不到 {flag} 对应的 Init"
                flags[flag] = stmt.flag_value
            elif stmt.kind == "Drop":
                assert term.kind == "Return", "正常路径的 Drop 应在共同返回块"
                owner, flag = stmt.place.root, stmt.drop_flag
                if flag is None:
                    guards.append(f"always {owner}")
                else:
                    assert flag_owners.get(flag) == owner, f"{owner} 的 Drop 使用了其他守卫 {flag}"
                    assert flag in flags, f"{owner} 的守卫 {flag} 尚未写入"
                    guards.append(f"if_owned {owner}")
                    if not flags[flag]:
                        continue
                drops.append(owner)
            elif stmt.kind not in ("Init", "Move"):
                raise AssertionError(f"atJoin 出现未处理的语句 {stmt.kind}")

        if term.kind == "Return":
            assert branched, "正常路径未经过样例的 if"
            expected = ["before_branch", "in_arm"] if arm == 0 else ["before_branch"]
            assert calls == expected, f"调用正常边与样例不符: {calls}"
            return block_id, guards, drops
        if term.kind == "Call":
            assert term.normal_bb and term.failure_bb and term.normal_bb != term.failure_bb, term
            calls.append("in_arm" if branched else "before_branch")
            block_id = term.normal_bb
        elif term.kind == "Branch":
            assert not branched and len(term.targets) == 2 and term.targets[0] != term.targets[1], term
            branched = True
            block_id = term.targets[arm]
        elif term.kind == "Goto":
            block_id = term.target
        else:
            raise AssertionError(f"atJoin 出现未处理的终结符 {term.kind}")
    raise AssertionError("atJoin 正常路径出现回边")


def observations(graph):
    """分支声明的第一臂消费资源、第二臂保留资源；按实际 SetFlag 决定 Drop 是否执行。"""
    consume_exit, guards, consumed = _normal_arm(graph, 0)
    retain_exit, retain_guards, retained = _normal_arm(graph, 1)
    assert consume_exit == retain_exit and guards == retain_guards, "两臂应到达同一份返回清理程序"
    return (
        " ".join(("guards", *guards)),
        " ".join(("consume", *consumed)),
        " ".join(("retain", *retained)),
    )


if __name__ == "__main__":
    source = lowering.ROOT / "differential_cases" / "cleanup-conditional-after-join.lk"
    graphs, skipped = lowering.lower_lk_to_ownership_graphs(source.read_text(encoding="utf-8"))
    assert set(graphs) == {"atJoin"} and not skipped, (list(graphs), skipped)
    graph = graphs["atJoin"]
    errors = lowering.IR0.verify_ir2_invariants(graph)
    assert not errors, errors
    print(*observations(graph), sep="\n")
