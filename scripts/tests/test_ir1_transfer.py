"""独立 L0 检查整值所有权转移。"""

import unittest

from scripts.loan_kernel import ir0_graph as G, ir1_ownership as own


def _span(start):
    return G.Span(start, start + 1)


def _place_op(kind, local, start):
    return G.GraphStmt(kind, _span(start), place=G.Place(local))


def _transfer(source="original", destination="moved", start=6):
    return G.GraphStmt("Transfer", _span(start), place=G.Place(source), destination=G.Place(destination))


def _block(name, *stmts, kind="Return", **edges):
    return G.BasicBlock(name, stmts, G.GraphTerminator(kind, _span(0), **edges))


def _graph(*blocks, target_scope=0, target_type="Resource"):
    locals_by_name = {
        "original": G.LocalDecl("original", "Resource"),
        "moved": G.LocalDecl("moved", target_type, scope=target_scope),
    }
    return G.OwnershipGraph("example", "Ok", locals_by_name, "entry", {block.block_id: block for block in blocks})


class Ir1TransferTests(unittest.TestCase):
    def test_transfer_makes_the_destination_available_and_consumes_source(self):
        initial = (_place_op("Init", "original", 2), _transfer(), _place_op("Move", "moved", 8))
        for later, expected in (((), "accept"), ((_place_op("Move", "original", 11),), "reject")):
            with self.subTest(expected=expected):
                result = own.analyze(_graph(_block("entry", *initial, *later)))
                self.assertEqual(expected, result.verdict)
                self.assertEqual([own.OwnershipDiagnostic("MOVE_UNAVAILABLE", "original", _span(11))] if later else [],
                                 list(result.diagnostics))

    def test_transfer_reads_the_original_move_span_and_field_loan_span(self):
        init = _place_op("Init", "original", 1)
        begin = G.GraphStmt("LoanBegin", _span(3), place=G.Place("original", ("field",)), loan="L", loan_kind="Shared")
        end = G.GraphStmt("LoanEnd", _span(8), loan="L")
        for prefix, suffix, expected in (
            ((), (), own.OwnershipDiagnostic("MOVE_UNAVAILABLE", "original", _span(6))),
            ((init, begin), (end,), own.OwnershipDiagnostic("LOAN_CONFLICT", "original", _span(6), _span(3))),
        ):
            with self.subTest(code=expected.code):
                result = own.analyze(_graph(_block("entry", *prefix, _transfer(), *suffix)))
                self.assertEqual("reject", result.verdict)
                self.assertEqual((expected,), result.diagnostics)

    def test_failed_transfer_keeps_both_source_and_target_witnesses_after_a_join(self):
        graph = _graph(
            _block("entry", kind="Branch", targets=("left", "right")),
            _block("left", _place_op("Init", "original", 1), kind="Goto", target="join"),
            _block("right", kind="Goto", target="join"),
            _block("join", _transfer(start=20), _place_op("Move", "moved", 8)),
        )
        result = own.analyze(graph)
        self.assertEqual("reject", result.verdict)
        self.assertEqual((
            own.OwnershipDiagnostic("MOVE_UNAVAILABLE", "moved", _span(8)),
            own.OwnershipDiagnostic("MOVE_UNAVAILABLE", "original", _span(20)),
        ), result.diagnostics)

    def test_destination_cannot_hold_another_resource_on_any_predecessor(self):
        graph = _graph(
            _block("entry", _place_op("Init", "original", 1), kind="Branch", targets=("left", "right")),
            _block("left", _place_op("Init", "moved", 3), kind="Goto", target="join"),
            _block("right", kind="Goto", target="join"),
            _block("join", _transfer()),
        )
        result = own.analyze(graph)
        self.assertEqual("invalid-graph", result.verdict)
        self.assertIn("目标", result.detail)
        self.assertFalse(result.diagnostics)

    def test_same_place_mismatched_types_and_closed_destination_are_structural(self):
        init = _place_op("Init", "original", 1)
        graphs = (
            _graph(_block("entry", init, _transfer(destination="original"))),
            _graph(_block("entry", init, _transfer()), target_type="Other"),
            _graph(_block("entry", init, _transfer()), target_scope=1),
        )
        for graph in graphs:
            with self.subTest(graph=graph):
                result = own.analyze(graph)
                self.assertEqual("invalid-graph", result.verdict)
                self.assertFalse(result.diagnostics)

    def test_scoped_destination_must_be_open_before_transfer(self):
        live = G.GraphStmt("StorageLive", _span(3), local="moved")
        dead = G.GraphStmt("StorageDead", _span(10), local="moved")
        graph = _graph(_block("entry", _place_op("Init", "original", 1), live, _transfer(),
                              _place_op("Move", "moved", 8), dead), target_scope=1)
        result = own.analyze(graph)
        self.assertEqual("accept", result.verdict)

    def test_projected_transfer_stays_outside_whole_value_slice(self):
        transfer = G.GraphStmt("Transfer", _span(6), place=G.Place("original", ("field",)),
                               destination=G.Place("moved"))
        result = own.analyze(_graph(_block("entry", transfer)))
        self.assertEqual("unsupported", result.verdict)
        self.assertIn("Transfer 含投影", result.detail)
        self.assertFalse(result.diagnostics)
