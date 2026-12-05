"""核对 #518 两个同步调用中，原生诊断、K1 消息和独立图各自提供的冲突证据。"""

from dataclasses import asdict

from . import ir0_graph as ir, ir1_ownership, ir1_straight_line, kernel_differential as baseline


def matches_native_conflict(observation, source, move, borrowed, formal):
    errors = [d for d in observation.get("diagnostics", []) if d.get("severity") == "error"]
    if len(errors) != 1:
        return False
    diagnostic, = errors
    details = diagnostic.get("details")
    if not isinstance(details, list) or not all(isinstance(d, dict) for d in details):
        return False
    labels = [d for d in details if d.get("kind") == "label"]
    roles = {"conflicting loan starts here": borrowed, "selected parameter declared here": formal}
    return (diagnostic.get("code") == "L0135"
            and diagnostic.get("message") == "move conflicts with an active loan"
            and baseline.matches_v1_location(diagnostic.get("primary"), source, *move)
            and len(labels) == len(roles)
            and all(any(d.get("message") == role
                        and baseline.matches_v1_location(d.get("location"), source, *anchor)
                        for d in labels) for role, anchor in roles.items()))


def _graph_witness(model, borrow, move, borrowed_place):
    """用同一图对象核对实际所有权诊断及产生该诊断的实参操作。"""
    try:
        built = ir1_straight_line.build_graphs(model.read_bytes().decode("utf-8"))
        if built.unsupported or set(built.graphs) != {"transfer"}:
            return False, {"verdict": "OUT_OF_SCOPE", "reason": "expected a single supported transfer graph"}
        graph = built.graphs["transfer"]
        analysis = ir1_ownership.analyze(graph)
    except ir1_straight_line.InvalidGraph as error:
        return False, {"verdict": "INVALID_GRAPH", "reason": str(error)}
    except Exception as error:
        return False, {"verdict": "ERROR", "reason": f"{type(error).__name__}: {error}"}
    evidence = {"verdict": analysis.verdict.upper().replace("-", "_"),
                "diagnostics": [asdict(d) for d in analysis.diagnostics]}
    if analysis.detail:
        evidence["reason"] = analysis.detail
    if analysis.verdict != "reject":
        return False, evidence
    borrowed = baseline.source_span(model, *borrow)
    moved = baseline.source_span(model, *move)
    if borrowed is None or moved is None:
        return False, evidence
    borrow_span, move_span = ir.Span(*borrowed[1:]), ir.Span(*moved[1:])
    entry = graph.blocks[graph.entry]
    # 两个实参都在同一直接调用中求值，中间没有释放、借用或其他操作。
    if len(entry.stmts) < 2 or entry.terminator is None:
        return False, evidence
    loan, movement = entry.stmts[-2:]
    evidence.update(loan=asdict(loan), movement=asdict(movement))
    # 诊断只给区间；同一区间若对应多个借用或移动站点，无法确认操作身份。
    sites = [(s.kind, s.span) for block in graph.blocks.values() for s in block.stmts]
    expected = ir1_ownership.OwnershipDiagnostic("LOAN_CONFLICT", "original", move_span, borrow_span)
    matched = (analysis.diagnostics == (expected,)
               and entry.terminator.kind == "Call"
               and entry.terminator.span == ir.Span(borrow_span.start - len(b"inspect("), move_span.end + 1)
               and sites.count(("LoanBegin", borrow_span)) == sites.count(("Move", move_span)) == 1
               and loan.kind == "LoanBegin" and loan.span == borrow_span and loan.loan_kind == "Shared"
               and loan.place == borrowed_place and loan.parent_loan is None
               and movement.kind == "Move" and movement.span == move_span
               and movement.place == ir.Place("original"))
    return matched, evidence


def compare_evidence(name, layout, koven, model, v1, prototype):
    """对两份固定源码的原样或换行布局单独比较三方原因。"""
    if layout not in ("original", "split"):
        raise ValueError(f"unknown layout: {layout}")
    borrowed = baseline.BORROW_REJECT_ANCHORS[name]
    move_line, prefix = (8, b", ") if layout == "original" else (9, b"")
    field = borrowed.split(".")[1:]
    formal_prefix = b"fun inspect(borrow first: " + (b"Int" if field else b"Resource") + b", "
    loan_arg = (8, borrowed.encode(), b"inspect(")
    native = matches_native_conflict(
        v1, koven, (move_line, b"original", prefix), loan_arg, (3, b"own second: Resource", formal_prefix)
    )
    # K1 的报错行定位 move，消息中的行号定位借用；消息只暴露访问种类和共享权限。
    reference = prototype.get("diagnostics") == [
        {"rule": "K1", "line": move_line, "message": "move 与第 8 行建立的 shared loan 冲突"}]
    graph_match, graph = _graph_witness(model, (8, b"&" + borrowed.encode(), b"inspect("),
                                       (move_line, b"move original", prefix), ir.Place("original", tuple(field)))
    observations = {"v1": v1, "prototype": prototype, "graph": graph}
    result = {"v1_evidence": v1.get("diagnostics"), "prototype_evidence": prototype.get("diagnostics"),
              "graph_evidence": graph,
              "engine_verdicts": {engine: obs["verdict"] for engine, obs in observations.items()}}
    reasons = {engine: obs["reason"] for engine, obs in observations.items() if "reason" in obs}
    if reasons:
        result["engine_reasons"] = reasons
    comparisons = []
    for engine, observation, matched in (("v1", v1, native), ("prototype", prototype, reference),
                                         ("graph", graph, graph_match)):
        verdict = observation.get("verdict")
        value = (verdict == "REJECT" and matched) if verdict in baseline.COMPARABLE_VERDICTS else None
        result[f"{engine}_cause_matched"] = value
        comparisons.append(value)
    result["status"] = ("not_compared" if None in comparisons else
                        "matched" if all(comparisons) else "mismatch")
    return result
