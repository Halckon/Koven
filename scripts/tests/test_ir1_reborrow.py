"""离线图上单层整值 Inout 重借。"""

import unittest

from scripts.loan_kernel import ir0_graph as G, ir1_ownership as own


def _span(start):
    return G.Span(start, start + 1)


def _access(kind, start):
    return G.GraphStmt(kind, _span(start), place=G.Place("value"))


def _begin(loan, kind, start, *, parent=None, place=G.Place("value")):
    return G.GraphStmt("LoanBegin", _span(start), place=place, loan=loan, loan_kind=kind, parent_loan=parent)


def _end(loan, start):
    return G.GraphStmt("LoanEnd", _span(start), loan=loan)


def _block(name, *stmts, kind="Return", **edges):
    return G.BasicBlock(name, stmts, G.GraphTerminator(kind, _span(0), **edges))


def _graph(*blocks):
    locals_by_name = {name: G.LocalDecl(name, "Resource", mutability="Var") for name in ("value", "other")}
    return G.OwnershipGraph("example", "Ok", locals_by_name, "entry", {block.block_id: block for block in blocks})


class Ir1ReborrowTests(unittest.TestCase):
    def test_each_child_can_release_its_rights_to_the_parent_at_call_return(self):
        setup = _block("entry", _access("Init", 1), _begin("parent", "Exclusive", 3),
                       _begin("first", "Exclusive", 5, parent="parent"), kind="Call", normal_bb="first_return")
        next_call = _block("first_return", _end("first", 7), _begin("second", "Shared", 9, parent="parent"),
                           kind="Call", normal_bb="second_return")
        for end_parent in (True, False):
            with self.subTest(end_parent=end_parent):
                tail = ((_end("parent", 12), _access("Move", 14)) if end_parent else
                        (_access("Move", 14), _end("parent", 16)))
                finish = _block("second_return", _end("second", 11), *tail)
                result = own.analyze(_graph(setup, next_call, finish))
                if end_parent:
                    self.assertEqual("accept", result.verdict)
                    self.assertFalse(result.diagnostics)
                else:
                    self.assertEqual("reject", result.verdict)
                    self.assertEqual((own.OwnershipDiagnostic("LOAN_CONFLICT", "value", _span(14), _span(3)),),
                                     result.diagnostics)

    def test_reborrow_skips_only_the_granting_parent_and_preserves_sibling_conflicts(self):
        for first, second, expected in (
            ("Shared", "Shared", "accept"),
            ("Shared", "Exclusive", "reject"),
            ("Exclusive", "Shared", "reject"),
            ("Exclusive", "Exclusive", "reject"),
        ):
            with self.subTest(first=first, second=second):
                graph = _graph(_block(
                    "entry", _access("Init", 1), _begin("parent", "Exclusive", 3),
                    _begin("left", first, 5, parent="parent"), _begin("right", second, 7, parent="parent"),
                    _end("right", 9), _end("left", 11), _end("parent", 13),
                ))
                result = own.analyze(graph)
                self.assertEqual(expected, result.verdict)
                diagnostics = ((own.OwnershipDiagnostic("LOAN_CONFLICT", "value", _span(7), _span(5)),)
                               if expected == "reject" else ())
                self.assertEqual(diagnostics, result.diagnostics)

    def test_a_parent_must_be_active_on_every_predecessor(self):
        graph = _graph(
            _block("entry", _access("Init", 1), kind="Branch", targets=("left", "right")),
            _block("left", _begin("parent", "Exclusive", 3), kind="Goto", target="join"),
            _block("right", kind="Goto", target="join"),
            _block("join", _begin("child", "Shared", 5, parent="parent"), _end("child", 7), _end("parent", 9)),
        )
        result = own.analyze(graph)
        self.assertEqual("invalid-graph", result.verdict)
        self.assertIn("父借用", result.detail)
        self.assertIn("LoanBegin", result.detail)
        self.assertFalse(result.diagnostics)

    def test_parent_cannot_end_when_a_child_may_still_be_active(self):
        graph = _graph(
            _block("entry", _access("Init", 1), _begin("parent", "Exclusive", 3), kind="Branch", targets=("left", "right")),
            _block("left", _begin("child", "Shared", 5, parent="parent"), kind="Goto", target="join"),
            _block("right", kind="Goto", target="join"),
            _block("join", _end("parent", 9)),
        )
        result = own.analyze(graph)
        self.assertEqual("invalid-graph", result.verdict)
        self.assertIn("LoanEnd", result.detail)
        self.assertIn("child", result.detail)
        self.assertFalse(result.diagnostics)

    def test_missing_parent_ended_parent_and_wrong_root_are_graph_errors(self):
        init = _access("Init", 1)
        parent = _begin("parent", "Exclusive", 3)
        child = _begin("child", "Shared", 7, parent="parent")
        for ops, detail in (
            ((init, child, _end("child", 9)), "STRUCT_LOAN"),
            ((init, parent, _end("parent", 5), child, _end("child", 9)), "父借用"),
            ((init, parent, _begin("child", "Shared", 7, parent="parent", place=G.Place("other"))), "同根"),
        ):
            with self.subTest(detail=detail):
                result = own.analyze(_graph(_block("entry", *ops)))
                self.assertEqual("invalid-graph", result.verdict)
                self.assertIn(detail, result.detail)
                self.assertFalse(result.diagnostics)

    def test_multi_level_shared_parent_and_projected_reborrows_remain_outside_slice(self):
        init = _access("Init", 1)
        parent = _begin("parent", "Exclusive", 3)
        for tail in (
            (_begin("child", "Exclusive", 5, parent="parent"), _begin("grandchild", "Shared", 7, parent="child")),
            (_begin("child", "Shared", 5, parent="parent", place=G.Place("value", ("field",))),),
        ):
            with self.subTest(tail=tail):
                result = own.analyze(_graph(_block("entry", init, parent, *tail)))
                self.assertEqual("unsupported", result.verdict)
                self.assertFalse(result.diagnostics)
        shared = _begin("parent", "Shared", 3)
        child = _begin("child", "Shared", 5, parent="parent")
        self.assertEqual("unsupported", own.analyze(_graph(_block("entry", init, shared, child))).verdict)
