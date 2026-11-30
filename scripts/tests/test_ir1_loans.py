"""独立图上同步整值借用与移动。"""

import unittest
from unittest.mock import patch

from scripts.loan_kernel import ir0_graph, ir1_ownership


G = ir0_graph


def _span(start):
    return G.Span(start, start + 1)


def _place_op(kind, local, start):
    return G.GraphStmt(kind, _span(start), place=G.Place(local))


def _begin(loan, local, kind, start):
    return G.GraphStmt("LoanBegin", _span(start), place=G.Place(local), loan=loan, loan_kind=kind)


def _end(loan, start):
    return G.GraphStmt("LoanEnd", _span(start), loan=loan)


def _block(name, stmts, kind="Return", **edges):
    return G.BasicBlock(name, tuple(stmts), G.GraphTerminator(kind, _span(0), **edges))


def _graph(*blocks, scope=0, mutable=()):
    locals_by_name = {
        name: G.LocalDecl(name, "Resource", scope=scope if name == "value" else 0,
                          mutability="Var" if name in mutable else "Val")
        for name in ("value", "other")
    }
    return G.OwnershipGraph("example", "Ok", locals_by_name, "entry", {
        block.block_id: block for block in blocks
    })


class Ir1LoanTests(unittest.TestCase):
    def test_move_conflict_has_access_and_borrow_anchors(self):
        for kind in ("Shared", "Exclusive"):
            begin = _begin("loan", "value", kind, 10)
            end = _end("loan", 14)
            for ops, expected in (
                ((begin, _place_op("Move", "value", 12), end), "reject"),
                ((begin, end, _place_op("Move", "value", 17)), "accept"),
                ((begin, _place_op("Move", "other", 12), end), "accept"),
            ):
                with self.subTest(kind=kind, ops=ops):
                    init = (_place_op("Init", "value", 1), _place_op("Init", "other", 3))
                    graph = _graph(_block("entry", (*init, *ops)), mutable=("value",) if kind == "Exclusive" else ())
                    with patch.object(G, "verify_ir2_invariants", side_effect=AssertionError("析构校验不能参与判定")):
                        result = ir1_ownership.analyze(graph)
                    self.assertEqual(expected, result.verdict)
                    if expected == "reject":
                        self.assertEqual((ir1_ownership.OwnershipDiagnostic(
                            "LOAN_CONFLICT", "value", _span(12), conflict_span=_span(10),
                        ),), result.diagnostics)
                    else:
                        self.assertFalse(result.diagnostics)

    def test_loan_overlap_depends_on_kind_and_whole_value_identity(self):
        for left, right, right_local, expected in (
            ("Shared", "Shared", "value", "accept"),
            ("Shared", "Exclusive", "value", "reject"),
            ("Exclusive", "Shared", "value", "reject"),
            ("Exclusive", "Exclusive", "value", "reject"),
            ("Exclusive", "Exclusive", "other", "accept"),
        ):
            with self.subTest(left=left, right=right, right_local=right_local):
                graph = _graph(_block("entry", (
                    _place_op("Init", "value", 1), _place_op("Init", "other", 3),
                    _begin("first", "value", left, 8), _begin("second", right_local, right, 12),
                    _end("second", 14), _end("first", 15),
                )), mutable=("value", "other"))
                result = ir1_ownership.analyze(graph)
                self.assertEqual(expected, result.verdict)
                if expected == "reject":
                    self.assertEqual((ir1_ownership.OwnershipDiagnostic(
                        "LOAN_CONFLICT", "value", _span(12), conflict_span=_span(8),
                    ),), result.diagnostics)
                else:
                    self.assertFalse(result.diagnostics)

    def test_exclusive_loan_requires_mutable_whole_root(self):
        ops = (_place_op("Init", "value", 1), _begin("loan", "value", "Exclusive", 4), _end("loan", 8))
        for mutable, expected in (((), "reject"), (("value",), "accept")):
            with self.subTest(mutable=mutable):
                result = ir1_ownership.analyze(_graph(_block("entry", ops), mutable=mutable))
                self.assertEqual(expected, result.verdict)
                if expected == "reject":
                    self.assertEqual((ir1_ownership.OwnershipDiagnostic(
                        "LOAN_IMMUTABLE", "value", _span(4),
                    ),), result.diagnostics)
                else:
                    self.assertFalse(result.diagnostics)

    def test_shared_field_overlaps_an_exclusive_borrow_of_its_root(self):
        field = G.GraphStmt("LoanBegin", _span(4), place=G.Place("value", ("field",)),
                            loan="field", loan_kind="Shared")
        for local, expected in (("value", "reject"), ("other", "accept")):
            with self.subTest(local=local):
                graph = _graph(_block("entry", (
                    _place_op("Init", "value", 1), _place_op("Init", "other", 2), field,
                    _begin("whole", local, "Exclusive", 6), _end("whole", 8), _end("field", 10),
                )), mutable=("value", "other"))
                result = ir1_ownership.analyze(graph)
                self.assertEqual(expected, result.verdict)
                if expected == "reject":
                    self.assertEqual((ir1_ownership.OwnershipDiagnostic(
                        "LOAN_CONFLICT", "value", _span(6), conflict_span=_span(4),
                    ),), result.diagnostics)
                else:
                    self.assertFalse(result.diagnostics)

    def test_shared_loans_each_end_independently(self):
        first, second = _begin("z", "value", "Shared", 4), _begin("a", "value", "Shared", 8)
        move = _place_op("Move", "value", 12)
        for tail, conflict in (
            ((move, _end("a", 14), _end("z", 15)), 4),
            ((_end("z", 10), move, _end("a", 14)), 8),
        ):
            with self.subTest(conflict=conflict):
                graph = _graph(_block("entry", (_place_op("Init", "value", 1), first, second, *tail)))
                result = ir1_ownership.analyze(graph)
                self.assertEqual("reject", result.verdict)
                self.assertEqual((ir1_ownership.OwnershipDiagnostic(
                    "LOAN_CONFLICT", "value", _span(12), conflict_span=_span(conflict),
                ),), result.diagnostics)

    def test_begin_rejects_moved_values(self):
        graph = _graph(_block("entry", (
            _place_op("Init", "value", 1), _place_op("Move", "value", 4),
            _begin("loan", "value", "Shared", 8), _end("loan", 10),
        )))
        result = ir1_ownership.analyze(graph)
        self.assertEqual("reject", result.verdict)
        self.assertEqual((ir1_ownership.OwnershipDiagnostic(
            "LOAN_UNAVAILABLE", "value", _span(8),
        ),), result.diagnostics)

    def test_call_normal_edge_preserves_each_loan_until_its_continuation_end(self):
        entry = _block("entry", (_place_op("Init", "value", 1), _begin("loan", "value", "Shared", 8)),
                       "Call", normal_bb="continue")
        for continuation, verdict, detail in (
            ((_end("loan", 12), _place_op("Move", "value", 15)), "accept", ""),
            ((), "invalid-graph", "Return"),
        ):
            with self.subTest(continuation=continuation):
                graph = _graph(entry, _block("continue", continuation))
                result = ir1_ownership.analyze(graph)
                self.assertEqual(verdict, result.verdict)
                self.assertIn(detail, result.detail)
                self.assertFalse(result.diagnostics)

    def test_call_failure_edges_and_malformed_normal_edges_stay_distinct(self):
        blocks = (_block("continue", ()), _block("failure", ()))
        for edges, expected in (
            ({"normal_bb": "continue", "failure_bb": "failure"}, "unsupported"),
            ({"failure_bb": "failure"}, "invalid-graph"),
            ({"normal_bb": "continue", "target": "failure"}, "invalid-graph"),
        ):
            with self.subTest(edges=edges):
                graph = _graph(_block("entry", (), "Call", **edges), *blocks)
                result = ir1_ownership.analyze(graph)
                self.assertEqual(expected, result.verdict)
                self.assertIn("Call", result.detail)
                self.assertFalse(result.diagnostics)

    def test_common_loan_end_requires_activity_on_all_predecessors(self):
        graph = _graph(
            _block("entry", (_place_op("Init", "value", 1),), "Branch", targets=("left", "right")),
            _block("left", (_begin("loan", "value", "Shared", 7),), "Goto", target="join"),
            _block("right", (), "Goto", target="join"),
            _block("join", (_end("loan", 13),)),
        )
        result = ir1_ownership.analyze(graph)
        self.assertEqual("invalid-graph", result.verdict)
        self.assertIn("join: LoanEnd", result.detail)
        self.assertFalse(result.diagnostics)

    def test_loop_restarts_the_same_loan_site_only_when_previously_ended(self):
        for tail, expected in (((_end("loan", 11),), "accept"), ((), "invalid-graph")):
            with self.subTest(tail=tail):
                graph = _graph(
                    _block("entry", (_place_op("Init", "value", 1),), "Goto", target="head"),
                    _block("head", (), "Branch", targets=("body", "exit")),
                    _block("body", (_begin("loan", "value", "Shared", 9), *tail), "Goto", target="head"),
                    _block("exit", ()),
                )
                result = ir1_ownership.analyze(graph)
                self.assertEqual(expected, result.verdict)
                if expected == "invalid-graph":
                    self.assertIn("body: LoanBegin", result.detail)
                self.assertFalse(result.diagnostics)

    def test_unclean_scope_exit_does_not_masquerade_as_source_rejection(self):
        live = G.GraphStmt("StorageLive", _span(1), local="value")
        dead = G.GraphStmt("StorageDead", _span(10), local="value")
        graph = _graph(_block("entry", (live, _place_op("Init", "value", 3),
                                        _begin("loan", "value", "Shared", 7), dead, _end("loan", 12))), scope=1)
        result = ir1_ownership.analyze(graph)
        self.assertEqual("invalid-graph", result.verdict)
        self.assertIn("StorageDead", result.detail)
        self.assertFalse(result.diagnostics)

    def test_out_of_slice_loan_forms_and_bad_operands_stay_distinct(self):
        shared = _begin("loan", "value", "Shared", 5)
        projected_reservation = G.GraphStmt("LoanBegin", _span(5), place=G.Place("value", ("field",)),
                                           loan="loan", loan_kind="Reserved")
        activate = G.GraphStmt("LoanActivate", _span(7), loan="loan")
        projection = G.GraphStmt("LoanBegin", _span(9), place=G.Place("value", ("field", "nested")),
                                 loan="projected", loan_kind="Shared")
        exclusive_projection = G.GraphStmt("LoanBegin", _span(9), place=G.Place("value", ("field",)),
                                           loan="projected", loan_kind="Exclusive")
        reborrow = G.GraphStmt("LoanBegin", _span(10), place=G.Place("value"), loan="child",
                               loan_kind="Shared", parent_loan="loan")
        bad_end = G.GraphStmt("LoanEnd", _span(11), place=G.Place("value"), loan="loan")
        for ops, expected in (
            ((projected_reservation,), "unsupported"), ((shared, activate), "invalid-graph"),
            ((projection,), "unsupported"), ((exclusive_projection,), "unsupported"),
            ((shared, bad_end), "invalid-graph"), ((shared, _begin("loan", "other", "Shared", 13)), "invalid-graph"),
        ):
            with self.subTest(ops=ops):
                graph = _graph(_block("entry", ops))
                result = ir1_ownership.analyze(graph)
                self.assertEqual(expected, result.verdict)
                self.assertFalse(result.diagnostics)

        unclosed = _graph(_block("entry", (_place_op("Init", "value", 1), shared, reborrow)))
        result = ir1_ownership.analyze(unclosed)
        self.assertEqual("invalid-graph", result.verdict)
        self.assertIn("Return 可能遗留活跃借用", result.detail)
        self.assertFalse(result.diagnostics)
