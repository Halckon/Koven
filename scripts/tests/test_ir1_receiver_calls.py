"""验证中立图按两阶段调用证据分开保留、实参和激活。"""

from dataclasses import replace
import unittest
from unittest.mock import patch

from scripts.loan_kernel import checker, ir0_graph, ir1_ownership, ir1_receiver_calls as calls


class ReceiverCallTests(unittest.TestCase):
    def test_receiver_probes_keep_reservation_and_argument_anchors_distinct(self):
        for name, fixture in calls.FIXTURES.items():
            with self.subTest(name=name), patch.object(checker, "check", side_effect=AssertionError("old checker")):
                source = calls.CORPUS / f"{name}.ko"
                graph = calls.build_fixture(source, fixture)
                self.assertEqual([], ir0_graph.verify_structure(graph))
                result = ir1_ownership.analyze(graph)
                self.assertTrue(calls.matches_graph(source, fixture, result), result)
                if fixture.conflict:
                    diagnostic, = result.diagnostics
                    self.assertGreater(diagnostic.span.start, diagnostic.conflict_span.start)

    def test_receiver_calls_keep_their_verdict_after_normal_return_cleanup(self):
        # IR2 接收显式清理后的图，正常返回时只析构仍存活的 worker。
        for name, expected in (
            ("receiver-reservation-completed-read", []),
            ("receiver-reservation-live-shared", ["TWO_PHASE_ACTIVATE_CONFLICT"]),
            ("receiver-reservation-move", ["MOVE_WHILE_BORROWED"]),
        ):
            with self.subTest(name=name):
                source = calls.CORPUS / f"{name}.ko"
                fixture = calls.FIXTURES[name]
                graph = calls.build_fixture(source, fixture)
                if fixture.argument_effect != "move":
                    block = graph.blocks["return"]
                    drop = ir0_graph.GraphStmt("Drop", block.terminator.span, "ImplicitDrop",
                                               place=ir0_graph.Place("worker"), drop_policy="Immediate")
                    returned = replace(block, stmts=(*block.stmts, drop))
                    graph = replace(graph, blocks={**graph.blocks, "return": returned})
                errors = ir0_graph.verify_ir2_invariants(graph)
                self.assertEqual(expected, [error.partition(":")[0] for error in errors])
