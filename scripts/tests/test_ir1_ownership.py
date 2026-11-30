"""独立图上整值初始化与移动判定。"""

from pathlib import Path
import unittest
from unittest.mock import patch

from scripts.loan_kernel import ir0_graph, ir1_ownership, ir1_straight_line


G = ir0_graph
CORPUS = Path(__file__).resolve().parents[1] / "loan_kernel" / "differential_cases"


def _stmt(kind, start):
    return G.GraphStmt(kind, G.Span(start, start + 1), place=G.Place("value"))


def _block(name, stmts, kind, **edges):
    return G.BasicBlock(name, tuple(stmts), G.GraphTerminator(kind, G.Span(0, 0), **edges))


def _graph(*blocks, scope=0):
    return G.OwnershipGraph("example", "Ok", {"value": G.LocalDecl("value", "Resource", scope=scope)}, "entry", {
        block.block_id: block for block in blocks
    })


class Ir1OwnershipTests(unittest.TestCase):
    def test_straight_line_fixtures_are_judged_without_the_drop_verifier(self):
        with patch.object(G, "verify_ir2_invariants", side_effect=AssertionError("析构校验不能参与判定")):
            for case, verdict in (("move-to-local", "accept"), ("use-after-move", "reject")):
                with self.subTest(case=case):
                    source = (CORPUS / f"{case}.lk").read_text(encoding="utf-8")
                    report = ir1_straight_line.build_graphs(source)
                    result = ir1_ownership.analyze(report.graphs["transfer"])
                    self.assertEqual(verdict, result.verdict)
                    if verdict == "accept":
                        self.assertFalse(result.diagnostics)
                    else:
                        start = source.encode("utf-8").rindex(b"move original")
                        self.assertEqual((ir1_ownership.OwnershipDiagnostic(
                            "MOVE_UNAVAILABLE", "original", G.Span(start, start + len(b"move original")),
                        ),), result.diagnostics)

    def test_join_requires_availability_from_every_reachable_predecessor(self):
        for left_ops, verdict in (((), "accept"), ((_stmt("Move", 19),), "reject")):
            with self.subTest(verdict=verdict):
                graph = _graph(
                    _block("entry", (_stmt("Init", 1),), "Branch", targets=("left", "right")),
                    _block("left", left_ops, "Goto", target="join"),
                    _block("right", (), "Goto", target="join"),
                    _block("join", (_stmt("Move", 24),), "Return"),
                )
                result = ir1_ownership.analyze(graph)
                self.assertEqual(verdict, result.verdict)
                self.assertEqual([G.Span(24, 25)] if verdict == "reject" else [], [
                    diagnostic.span for diagnostic in result.diagnostics
                ])

    def test_backedge_can_invalidate_an_earlier_visit_to_a_block(self):
        for body, expected in (
            ((_stmt("Move", 9),), [G.Span(9, 10), G.Span(18, 19)]),
            ((_stmt("Move", 9), _stmt("Init", 12)), []),
        ):
            with self.subTest(body=body):
                graph = _graph(
                    _block("entry", (_stmt("Init", 1),), "Goto", target="head"),
                    _block("head", (), "Branch", targets=("body", "exit")),
                    _block("body", body, "Goto", target="head"),
                    _block("exit", (_stmt("Move", 18),), "Return"),
                )
                result = ir1_ownership.analyze(graph)
                self.assertEqual("reject" if expected else "accept", result.verdict)
                self.assertEqual(expected, [diagnostic.span for diagnostic in result.diagnostics])

    def test_loop_reopens_scoped_storage_every_iteration(self):
        live = G.GraphStmt("StorageLive", G.Span(1, 2), local="value")
        dead = G.GraphStmt("StorageDead", G.Span(9, 10), local="value")
        use = (_stmt("Init", 3), _stmt("Move", 5))
        for ops, verdict, detail in (
            ((live, *use, dead), "accept", ""),
            ((*use, dead), "invalid-graph", "Init"),
            ((live, *use), "invalid-graph", "StorageLive"),
        ):
            with self.subTest(ops=ops):
                graph = _graph(
                    _block("entry", (), "Goto", target="head"),
                    _block("head", (), "Branch", targets=("body", "exit")),
                    _block("body", ops, "Goto", target="head"),
                    _block("exit", (), "Return"),
                    scope=1,
                )
                result = ir1_ownership.analyze(graph)
                self.assertEqual(verdict, result.verdict)
                self.assertFalse(result.diagnostics)
                self.assertIn(detail, result.detail)

    def test_closed_storage_makes_init_and_move_structural_errors(self):
        live = G.GraphStmt("StorageLive", G.Span(1, 2), local="value")
        dead = G.GraphStmt("StorageDead", G.Span(5, 6), local="value")
        for operation in ("Init", "Move"):
            with self.subTest(operation=operation):
                ops = (live, _stmt("Init", 3), dead, _stmt(operation, 7))
                graph = _graph(_block("entry", ops, "Return"), scope=1)
                result = ir1_ownership.analyze(graph)
                self.assertEqual("invalid-graph", result.verdict)
                self.assertIn(operation, result.detail)
                self.assertFalse(result.diagnostics)

        graph = _graph(_block("entry", (live, _stmt("Move", 3), dead), "Return"), scope=1)
        result = ir1_ownership.analyze(graph)
        self.assertEqual("reject", result.verdict)
        self.assertEqual(G.Span(3, 4), result.diagnostics[0].span)

    def test_join_requires_storage_to_be_live_on_every_predecessor(self):
        live = G.GraphStmt("StorageLive", G.Span(1, 2), local="value")
        graph = _graph(
            _block("entry", (), "Branch", targets=("left", "right")),
            _block("left", (live,), "Goto", target="join"),
            _block("right", (), "Goto", target="join"),
            _block("join", (_stmt("Init", 3),), "Return"),
            scope=1,
        )
        result = ir1_ownership.analyze(graph)
        self.assertEqual("invalid-graph", result.verdict)
        self.assertIn("join: Init", result.detail)
        self.assertFalse(result.diagnostics)

    def test_return_requires_explicit_storage_to_be_closed_on_every_path(self):
        live = G.GraphStmt("StorageLive", G.Span(1, 2), local="value")
        dead = G.GraphStmt("StorageDead", G.Span(5, 6), local="value")
        for right_ops, verdict in (((), "invalid-graph"), ((dead,), "accept")):
            with self.subTest(verdict=verdict):
                graph = _graph(
                    _block("entry", (live, _stmt("Init", 3)), "Branch", targets=("left", "right")),
                    _block("left", (dead,), "Goto", target="exit"),
                    _block("right", right_ops, "Goto", target="exit"),
                    _block("exit", (), "Return"),
                    scope=1,
                )
                result = ir1_ownership.analyze(graph)
                self.assertEqual(verdict, result.verdict)
                if verdict == "invalid-graph":
                    self.assertIn("exit: Return", result.detail)
                    self.assertFalse(result.diagnostics)

    def test_initial_state_needs_an_explicit_init_and_borrowed_parameters_are_outside_slice(self):
        graph = _graph(_block("entry", (_stmt("Move", 5),), "Return"))
        result = ir1_ownership.analyze(graph)
        self.assertEqual("reject", result.verdict)
        self.assertEqual((ir1_ownership.OwnershipDiagnostic("MOVE_UNAVAILABLE", "value", G.Span(5, 6)),),
                         result.diagnostics)

        borrowed = G.OwnershipGraph(graph.name, graph.status, {"value": G.LocalDecl("value", "Resource", mode="Borrow")},
                                    graph.entry, graph.blocks)
        result = ir1_ownership.analyze(borrowed)
        self.assertEqual("unsupported", result.verdict)
        self.assertFalse(result.diagnostics)

    def test_invalid_graph_and_unsupported_operation_do_not_become_rejections(self):
        cases = (
            (_block("entry", (), "Goto", target="absent"), "invalid-graph", "STRUCT_BLOCK"),
            (_block("entry", (), "Branch", targets=("entry",)), "invalid-graph", "Branch"),
            (_block("entry", (G.GraphStmt("Move", G.Span(1, 2)),), "Return"), "invalid-graph", "Move"),
            (_block("entry", (_stmt("Copy", 1),), "Return"), "unsupported", "Copy"),
            (_block("entry", (G.GraphStmt("Move", G.Span(1, 2), place=G.Place("value", ("field",))),),
                    "Return"), "unsupported", "Move"),
        )
        for block, expected, detail in cases:
            with self.subTest(block=block):
                result = ir1_ownership.analyze(_graph(block))
                self.assertEqual(expected, result.verdict)
                self.assertFalse(result.diagnostics)
                self.assertIn(detail, result.detail)

    def test_unreachable_predecessor_cannot_make_an_owner_unavailable(self):
        graph = _graph(
            _block("entry", (_stmt("Init", 1),), "Goto", target="join"),
            _block("unreachable", (), "Goto", target="join"),
            _block("join", (_stmt("Move", 6),), "Return"),
        )
        self.assertEqual("accept", ir1_ownership.analyze(graph).verdict)
