"""IR0 所有权图分层校验与故障注入测试（对齐 docs/proposals/ir0-ownership-graph-draft.md §2）。"""
from __future__ import annotations

import importlib.util
from pathlib import Path
import sys
import unittest

PATH = Path(__file__).resolve().parents[1] / "loan_kernel" / "ir0_graph.py"
SPEC = importlib.util.spec_from_file_location("ir0_graph", PATH)
IR0 = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = IR0
SPEC.loader.exec_module(IR0)

S = IR0.Span(0, 10)
P = IR0.Place


def _receiver_access(kind, root="worker"):
    policy = "Immediate" if kind == "Drop" else ""
    return IR0.GraphStmt(kind, S, place=P(root), drop_policy=policy)


def _begin(loan, kind, root="worker", *, parent=None, projections=()):
    origin = "TwoPhaseReceiver" if kind == "Reserved" else "Direct"
    return IR0.GraphStmt("LoanBegin", S, origin, place=P(root, projections), loan=loan, loan_kind=kind, parent_loan=parent)


def _activate(loan):
    return IR0.GraphStmt("LoanActivate", S, "TwoPhaseReceiver", loan=loan)


def _end(loan):
    return IR0.GraphStmt("LoanEnd", S, loan=loan)


class Ir2ReceiverReservationTests(unittest.TestCase):
    def verify(self, *operations):
        # 两个已初始化的可变槽均无清理义务，以独立观测每次操作的借用冲突。
        locals_by_name = {name: IR0.LocalDecl(name, "Cell", mutability="Var", move_only=False)
                          for name in ("worker", "other")}
        stmts = (_receiver_access("Init"), _receiver_access("Init", "other"), *operations)
        block = IR0.BasicBlock("entry", stmts, IR0.GraphTerminator("Return", S))
        graph = IR0.OwnershipGraph("receiver", "Ok", locals_by_name, "entry", {"entry": block})
        self.assertEqual([], IR0.verify_structure(graph))
        return [error.partition(":")[0] for error in IR0.verify_ir2_invariants(graph)]

    def test_reservation_protects_only_its_receiver_from_writes_moves_and_drops(self):
        for operation, code in (("Init", "INIT_WHILE_BORROWED"), ("Assign", "ASSIGN_WHILE_BORROWED"),
                                ("Move", "MOVE_WHILE_BORROWED"), ("Drop", "DROP_WHILE_BORROWED")):
            for root in ("worker", "other"):
                with self.subTest(operation=operation, root=root):
                    self.assertEqual([code] if root == "worker" else [], self.verify(
                        _begin("receiver", "Reserved"), _receiver_access(operation, root),
                        _activate("receiver"), _end("receiver"),
                    ))

    def test_new_exclusive_access_conflicts_before_either_call_activates(self):
        for kind in ("Exclusive", "Reserved"):
            for root in ("worker", "other"):
                with self.subTest(kind=kind, root=root):
                    activation = (_activate("argument"),) if kind == "Reserved" else ()
                    errors = self.verify(
                        _begin("receiver", "Reserved"), _begin("argument", kind, root), *activation,
                        _end("argument"), _activate("receiver"), _end("receiver"),
                    )
                    if root == "worker":
                        self.assertIn("LOAN_CONFLICT", errors)
                    else:
                        self.assertEqual([], errors)

    def test_receiver_allows_reads_only_between_reservation_and_activation(self):
        reserve, shared = _begin("a_receiver", "Reserved"), _begin("z_read", "Shared")
        activate, end = _activate("a_receiver"), _end("a_receiver")
        copy = _receiver_access("Copy")
        self.assertEqual([], self.verify(reserve, copy, shared, _end("z_read"), activate, end))
        self.assertEqual(["LOAN_CONFLICT"], self.verify(shared, reserve, _end("z_read"), activate, end))
        self.assertEqual(["TWO_PHASE_ACTIVATE_CONFLICT"], self.verify(reserve, shared, activate, _end("z_read"), end))
        self.assertEqual(["COPY_WHILE_EXCL_BORROWED", "LOAN_CONFLICT"],
                         self.verify(reserve, activate, copy, shared, _end("z_read"), end))

    def test_exclusive_child_cannot_gain_write_permission_from_a_readonly_parent(self):
        child = _begin("child", "Exclusive", parent="parent")
        for kind, expected in (("Exclusive", []), ("Shared", ["LOAN_CONFLICT"]), ("Reserved", ["LOAN_CONFLICT"])):
            with self.subTest(parent=kind):
                activation = (_activate("parent"),) if kind == "Reserved" else ()
                self.assertEqual(expected, self.verify(
                    _begin("parent", kind), child, _end("child"), *activation, _end("parent"),
                ))

    def test_activation_requires_a_still_reserved_receiver(self):
        for opening in ((_begin("loan", "Shared"),), (_begin("loan", "Reserved"), _activate("loan"))):
            with self.subTest(opening=opening):
                self.assertEqual(["LOAN_ACTIVATE_KIND"], self.verify(*opening, _activate("loan"), _end("loan")))

    def test_reopening_a_live_id_preserves_its_original_reservation(self):
        reserve, shared = _begin("r", "Reserved"), _begin("r", "Shared", "other")
        self.assertEqual(["LOAN_BEGIN_ACTIVE"], self.verify(reserve, shared, _activate("r"), _end("r")))
        self.assertEqual([], self.verify(reserve, _activate("r"), _end("r"), shared, _end("r")))

    def test_reborrow_needs_its_parent_live_at_the_begin_point(self):
        parent = _begin("p", "Shared")
        child = _begin("c", "Shared", parent="p")
        for operations in ((child, parent, _end("p")), (parent, _end("p"), child)):
            with self.subTest(operations=operations):
                self.assertEqual(["LOAN_PARENT_MISSING"], self.verify(*operations))
        self.assertEqual([], self.verify(parent, child, _end("c"), _end("p")))

    def test_reborrow_place_must_be_contained_in_parent_place(self):
        parent = _begin("p", "Shared", projections=("left",))
        for root, path, valid in (("worker", ("left",), True), ("worker", ("left", "value"), True),
                                  ("worker", (), False), ("worker", ("right",), False),
                                  ("other", ("left",), False)):
            with self.subTest(root=root, path=path):
                child = _begin("c", "Shared", root, parent="p", projections=path)
                if valid:
                    self.assertEqual([], self.verify(parent, child, _end("c"), _end("p")))
                else:
                    self.assertEqual(["LOAN_PARENT_PLACE"], self.verify(parent, child, _end("p")))

    def test_early_end_preserves_the_receiver_until_activation(self):
        self.assertEqual(["LOAN_END_RESERVED"], self.verify(
            _begin("r", "Reserved"), _end("r"), _activate("r"), _end("r"),
        ))

    def test_end_requires_an_active_id_at_that_point(self):
        begin, end = _begin("loan", "Shared"), _end("loan")
        for operations in ((end, begin, end), (begin, end, end)):
            with self.subTest(operations=operations):
                self.assertEqual(["LOAN_END_MISSING"], self.verify(*operations))

    def test_parent_survives_a_premature_end_until_its_child_ends(self):
        parent = _begin("p", "Exclusive")
        child = _begin("c", "Shared", parent="p")
        self.assertEqual(["LOAN_END_WITH_CHILD"], self.verify(parent, child, _end("p"), _end("c"), _end("p")))
        self.assertEqual([], self.verify(parent, child, _end("c"), _end("p")))


class Ir0GraphTests(unittest.TestCase):
    @staticmethod
    def _resource_exits(term):
        blocks = {
            "entry": IR0.BasicBlock("entry", (_receiver_access("Init"),), term),
            "cleanup": IR0.BasicBlock("cleanup", (_receiver_access("Drop"),), IR0.GraphTerminator("Return", S)),
            "missing": IR0.BasicBlock("missing", (), IR0.GraphTerminator("Return", S)),
        }
        return IR0.OwnershipGraph("exits", "Ok", {"worker": IR0.LocalDecl("worker", "Cell")}, "entry", blocks)

    def test_missing_or_misplaced_successors_cannot_hide_a_resource_exit(self):
        """边被删掉或填错槽时须先拒绝图，不能让 IR2 少走一条有清理义务的路径。"""
        for kind, edges in (
            ("Goto", {}),
            ("Branch", {"targets": ("cleanup",)}),
            ("Switch", {}),
            # 结构与资源检查各走一次后继。一次性迭代器会让第二遍漏掉未清理出口。
            ("Switch", {"targets": iter(("missing",))}),
            ("Branch", {"targets": None}),
            ("Branch", {"targets": "ab"}),
            ("Goto", {"target": []}),
            ("Call", {"normal_bb": "cleanup", "failure_bb": []}),
            ("Call", {"failure_bb": "cleanup"}),
            ("CheckedOp", {"normal_bb": "cleanup", "target": "cleanup"}),
            ("Fail", {"normal_bb": "cleanup"}),
            ("Return", {"target": "cleanup"}),
        ):
            with self.subTest(kind=kind):
                graph = self._resource_exits(IR0.GraphTerminator(kind, S, **edges))
                faults = IR0.verify_structure(graph)
                self.assertEqual(["STRUCT_EDGE"], [error.partition(":")[0] for error in faults])
                self.assertEqual(faults, IR0.verify_ir2_invariants(graph))

    def test_only_a_routed_failure_visits_the_failure_cleanup(self):
        """未路由的 Fail 直接终止；显式失败边和 Switch 的每个后继都要核对清理。"""
        for term, leak in (
            (IR0.GraphTerminator("Fail", S), False),
            (IR0.GraphTerminator("Fail", S, failure_bb="missing"), True),
            (IR0.GraphTerminator("CheckedOp", S, normal_bb="cleanup"), False),
            (IR0.GraphTerminator("CheckedOp", S, normal_bb="cleanup", failure_bb="missing"), True),
            (IR0.GraphTerminator("Switch", S, targets=("cleanup", "missing")), True),
        ):
            with self.subTest(term=term):
                graph = self._resource_exits(term)
                self.assertEqual([], IR0.verify_structure(graph))
                errors = IR0.verify_ir2_invariants(graph)
                self.assertEqual(["LEAK_ON_RETURN"] if leak else [], [e.partition(":")[0] for e in errors])

    def test_missing_place_cannot_hide_a_second_loan_begin(self):
        malformed = IR0.GraphStmt("LoanBegin", S, loan="receiver", loan_kind="Shared")
        block = IR0.BasicBlock("entry", (_begin("receiver", "Reserved"), malformed, _end("receiver")),
                               IR0.GraphTerminator("Return", S))
        graph = IR0.OwnershipGraph("missing_operand", "Ok", {"worker": IR0.LocalDecl("worker", "Cell")},
                                   "entry", {"entry": block})
        faults = IR0.verify_structure(graph)
        self.assertEqual(["STRUCT_LOAN"], [error.partition(":")[0] for error in faults])
        self.assertEqual(faults, IR0.verify_ir2_invariants(graph))

    def test_layer1_rejects_poisoned_and_structural_faults(self):
        """IR0 §2.5 #1 + #3：拒绝 Poisoned 图、悬空块/局部/loan、非法 Span/Origin 与带后继的 FatalAbort。"""
        base_locals = {"x": IR0.LocalDecl("x", "File")}
        poisoned = IR0.OwnershipGraph(
            name="poisoned",
            status="Poisoned",
            locals=base_locals,
            entry="bb0",
            blocks={"bb0": IR0.BasicBlock("bb0", (), IR0.GraphTerminator("Return", S))},
        )
        self.assertTrue(any("STRUCT_POISONED" in e for e in IR0.verify_structure(poisoned)))

        faulty = IR0.OwnershipGraph(
            name="faulty",
            status="Ok",
            locals=base_locals,
            entry="bb0",
            blocks={
                "bb0": IR0.BasicBlock(
                    "bb0",
                    (
                        IR0.GraphStmt("Init", IR0.Span(5, 2), "Direct", place=P("x")),
                        IR0.GraphStmt("Move", S, "UnknownOrigin", place=P("ghost")),
                        IR0.GraphStmt("LoanEnd", S, "Direct", loan="L_missing"),
                    ),
                    IR0.GraphTerminator("FatalAbort", S, target="bb_nowhere", reason="deinit_fail"),
                )
            },
        )
        errs = IR0.verify_structure(faulty)
        self.assertTrue(any("STRUCT_SPAN" in e for e in errs))
        self.assertTrue(any("STRUCT_ORIGIN" in e for e in errs))
        self.assertTrue(any("STRUCT_LOCAL" in e for e in errs))
        self.assertTrue(any("STRUCT_LOAN" in e for e in errs))
        self.assertTrue(any("STRUCT_FATAL_ABORT" in e for e in errs))
        self.assertTrue(any("STRUCT_BLOCK" in e for e in errs))

    def test_layer1_does_not_reject_user_use_after_move_caught_by_layer2(self):
        """IR0 §2.5 #1 分层边界：用户源码二次移动图结构完好（第一层通过），交由第二层报 USE_AFTER_MOVE。"""
        graph = IR0.OwnershipGraph(
            name="double_move",
            status="Ok",
            locals={"x": IR0.LocalDecl("x", "File")},
            entry="bb0",
            blocks={
                "bb0": IR0.BasicBlock(
                    "bb0",
                    (
                        IR0.GraphStmt("Init", S, "Direct", place=P("x")),
                        IR0.GraphStmt("Move", S, "Direct", place=P("x")),
                        IR0.GraphStmt("Move", S, "Direct", place=P("x")),
                    ),
                    IR0.GraphTerminator("Return", S),
                )
            },
        )
        self.assertEqual([], IR0.verify_structure(graph))
        errs = IR0.verify_ir2_invariants(graph)
        self.assertTrue(any("USE_AFTER_MOVE" in e for e in errs))

    def test_orthogonal_lexical_required_with_conditional_drop_flag_and_fault_injection(self):
        """IR0 §2.3：LexicalRequired 与 Conditional(DropFlagId) 正交组合；去掉标志故障注入必须报 DOUBLE_DROP。"""
        def build(use_flag: bool) -> IR0.OwnershipGraph:
            return IR0.OwnershipGraph(
                name="cond_drop",
                status="Ok",
                locals={"g": IR0.LocalDecl("g", "Guard", drop_policy="LexicalRequired")},
                entry="bb0",
                blocks={
                    "bb0": IR0.BasicBlock(
                        "bb0",
                        (
                            IR0.GraphStmt("Init", S, "Direct", place=P("g")),
                            IR0.GraphStmt("SetFlag", S, "ImplicitDrop", drop_flag="f_g", flag_value=True),
                        ),
                        IR0.GraphTerminator("Branch", S, targets=("bb_then", "bb_else")),
                    ),
                    "bb_then": IR0.BasicBlock(
                        "bb_then",
                        (
                            IR0.GraphStmt("Move", S, "Direct", place=P("g")),
                            IR0.GraphStmt("SetFlag", S, "ImplicitDrop", drop_flag="f_g", flag_value=False),
                        ),
                        IR0.GraphTerminator("Goto", S, target="bb_join"),
                    ),
                    "bb_else": IR0.BasicBlock(
                        "bb_else",
                        (),
                        IR0.GraphTerminator("Goto", S, target="bb_join"),
                    ),
                    "bb_join": IR0.BasicBlock(
                        "bb_join",
                        (
                            IR0.GraphStmt(
                                "Drop",
                                S,
                                "ImplicitDrop",
                                place=P("g"),
                                drop_policy="LexicalRequired",
                                drop_flag="f_g" if use_flag else None,
                            ),
                        ),
                        IR0.GraphTerminator("Return", S),
                    ),
                },
            )

        self.assertEqual([], IR0.verify_ir2_invariants(build(use_flag=True)))
        fault_errs = IR0.verify_ir2_invariants(build(use_flag=False))
        self.assertTrue(any("DOUBLE_DROP" in e for e in fault_errs))

    def test_call_failure_edge_cleanup_vs_fatal_abort(self):
        """IR0 §2.3（FD0 预留 #3）：Call failure_bb 须清理活跃资源，漏清报 LEAK_ON_RETURN；FatalAbort 不要求析构。"""
        def build(drop_on_fail: bool, fatal: bool) -> IR0.OwnershipGraph:
            fail_stmts = (
                (IR0.GraphStmt("Drop", S, "ImplicitDrop", place=P("f"), drop_policy="LexicalRequired"),)
                if drop_on_fail
                else ()
            )
            term = (
                IR0.GraphTerminator("FatalAbort", S, reason="deinit_failed")
                if fatal
                else IR0.GraphTerminator("Call", S, normal_bb="bb_ok", failure_bb="bb_fail")
            )
            blocks = {
                "bb0": IR0.BasicBlock(
                    "bb0",
                    (IR0.GraphStmt("Init", S, "Direct", place=P("f")),),
                    term,
                ),
            }
            if not fatal:
                blocks["bb_ok"] = IR0.BasicBlock(
                    "bb_ok",
                    (IR0.GraphStmt("Drop", S, "ImplicitDrop", place=P("f"), drop_policy="LexicalRequired"),),
                    IR0.GraphTerminator("Return", S),
                )
                blocks["bb_fail"] = IR0.BasicBlock(
                    "bb_fail",
                    fail_stmts,
                    IR0.GraphTerminator("Return", S),
                )
            return IR0.OwnershipGraph(
                name="call_fail_edge",
                status="Ok",
                locals={"f": IR0.LocalDecl("f", "File", drop_policy="LexicalRequired")},
                entry="bb0",
                blocks=blocks,
            )

        self.assertEqual([], IR0.verify_ir2_invariants(build(drop_on_fail=True, fatal=False)))
        leak_errs = IR0.verify_ir2_invariants(build(drop_on_fail=False, fatal=False))
        self.assertTrue(any("LEAK_ON_RETURN" in e for e in leak_errs))
        self.assertEqual([], IR0.verify_ir2_invariants(build(drop_on_fail=False, fatal=True)))

    def test_two_phase_loan_activate_allows_ended_shared_and_rejects_live_shared(self):
        """IR0 §2.3：LoanActivate 区分实参期已结束的临时共享读与持续到激活点的共享借用冲突。"""
        def build(end_shared_before_activate: bool) -> IR0.OwnershipGraph:
            stmts = [
                IR0.GraphStmt("Init", S, "Direct", place=P("v")),
                IR0.GraphStmt("LoanBegin", S, "TwoPhaseReceiver", place=P("v"), loan="L_recv", loan_kind="Reserved"),
                IR0.GraphStmt("LoanBegin", S, "Direct", place=P("v"), loan="L_arg", loan_kind="Shared"),
            ]
            if end_shared_before_activate:
                stmts.append(IR0.GraphStmt("LoanEnd", S, "Direct", loan="L_arg"))
            stmts.extend([
                IR0.GraphStmt("LoanActivate", S, "TwoPhaseReceiver", loan="L_recv"),
                IR0.GraphStmt("LoanEnd", S, "TwoPhaseReceiver", loan="L_recv"),
            ])
            if not end_shared_before_activate:
                stmts.append(IR0.GraphStmt("LoanEnd", S, "Direct", loan="L_arg"))
            stmts.append(IR0.GraphStmt("Drop", S, "ImplicitDrop", place=P("v"), drop_policy="Immediate"))
            return IR0.OwnershipGraph(
                name="two_phase",
                status="Ok",
                locals={"v": IR0.LocalDecl("v", "Vec")},
                entry="bb0",
                blocks={"bb0": IR0.BasicBlock("bb0", tuple(stmts), IR0.GraphTerminator("Return", S))},
            )

        self.assertEqual([], IR0.verify_ir2_invariants(build(end_shared_before_activate=True)))
        conflict_errs = IR0.verify_ir2_invariants(build(end_shared_before_activate=False))
        self.assertTrue(any("TWO_PHASE_ACTIVATE_CONFLICT" in e for e in conflict_errs))

    def test_shadow_diff_distinguishes_classification_from_a_closed_difference(self):
        """构图缺陷留在账本中，单独批准的放宽须可追溯。"""
        prod = {
            "ok_case": IR0.DiagnosticOutcome("ok_case", True),
            "span_diff": IR0.DiagnosticOutcome("span_diff", False, ("E_MOVE",), IR0.Span(10, 15)),
            "relaxed": IR0.DiagnosticOutcome("relaxed", False, ("E_BORROW",), IR0.Span(20, 25)),
        }
        graph = {
            "ok_case": IR0.DiagnosticOutcome("ok_case", True),
            "span_diff": IR0.DiagnosticOutcome("span_diff", False, ("E_MOVE",), IR0.Span(10, 18)),
            "relaxed": IR0.DiagnosticOutcome("relaxed", True),
        }
        approved = {"relaxed": "decision-123"}
        blocked = IR0.evaluate_shadow_diff(prod, graph, {"relaxed": "ApprovedRelaxation"},
                                          expected_cases=prod, approval_refs=approved)
        self.assertFalse(blocked.passes_differential_gate)
        self.assertEqual(("span_diff",), blocked.unexplained)

        classified = IR0.evaluate_shadow_diff(
            prod,
            graph,
            {"span_diff": "GraphBuilderBug", "relaxed": "ApprovedRelaxation"},
            expected_cases=prod, approval_refs=approved,
        )
        self.assertFalse(classified.passes_differential_gate)
        self.assertEqual(1, classified.matched)
        self.assertEqual((), classified.unexplained)

        graph["span_diff"] = prod["span_diff"]
        unapproved = IR0.evaluate_shadow_diff(prod, graph, {"relaxed": "ApprovedRelaxation"}, expected_cases=prod)
        self.assertFalse(unapproved.passes_differential_gate)
        closed = IR0.evaluate_shadow_diff(prod, graph, {"relaxed": "ApprovedRelaxation"},
                                         expected_cases=prod, approval_refs=approved)
        self.assertTrue(closed.passes_differential_gate)
        self.assertEqual((("relaxed", "decision-123"),), closed.approved)

    def test_a_declared_gate_needs_evidence_for_each_rejection_before_comparing_it(self):
        accept = IR0.DiagnosticOutcome("case", True)
        for codes, span in (((), IR0.Span(3, 4)), ((" ",), IR0.Span(3, 4)),
                            (("E",), None), (("E",), IR0.Span(3, 1)),
                            (("E",), IR0.Span(False, 1)), (("E",), IR0.Span(0, 1.0))):
            reject = IR0.DiagnosticOutcome("case", False, codes, span)
            for prod, graph in ((reject, reject), (accept, reject), (reject, accept)):
                with self.subTest(prod=prod, graph=graph):
                    report = IR0.evaluate_shadow_diff(
                        {"case": prod}, {"case": graph}, {"case": "ApprovedRelaxation"},
                        expected_cases=("case",), approval_refs={"case": "case-specific-decision"},
                    )
                    self.assertEqual(("case",), report.not_compared)
                    self.assertEqual((0, ()), (report.matched, report.approved))
                    self.assertFalse(report.passes_differential_gate)

    def test_shadow_diff_requires_both_outcomes_to_identify_the_indexed_case(self):
        left = IR0.DiagnosticOutcome("left", True)
        right = IR0.DiagnosticOutcome("right", True)
        for prod_result, graph_result in ((right, right), (left, right), (right, left)):
            with self.subTest(prod=prod_result.case_id, graph=graph_result.case_id):
                report = IR0.evaluate_shadow_diff(
                    {"left": prod_result, "right": right}, {"left": graph_result, "right": right},
                    {"left": "ApprovedRelaxation"}, expected_cases=("left", "right"),
                    approval_refs={"left": "decision-for-left"},
                )
                self.assertFalse(report.passes_differential_gate)
                self.assertEqual(1, report.matched)
                self.assertEqual(("left",), report.not_compared)
                self.assertEqual((), report.approved)

    def test_shadow_diff_requires_results_from_both_engines_for_the_declared_scope(self):
        case = {"case": IR0.DiagnosticOutcome("case", True)}
        self.assertFalse(IR0.evaluate_shadow_diff({}, {}, expected_cases=()).passes_differential_gate)
        self.assertFalse(IR0.evaluate_shadow_diff(case, case).passes_differential_gate)
        missing = IR0.evaluate_shadow_diff(case, {}, {"case": "ApprovedRelaxation"},
                                          expected_cases=("case", "absent"), approval_refs={"case": "decision-123"})
        self.assertFalse(missing.passes_differential_gate)
        self.assertEqual(("absent", "case"), missing.not_compared)
        self.assertEqual((), missing.approved)
        unexpected = IR0.evaluate_shadow_diff(case, case, expected_cases=("other",))
        self.assertFalse(unexpected.passes_differential_gate)
        self.assertEqual(("case",), unexpected.unexpected)


if __name__ == "__main__":
    unittest.main()
