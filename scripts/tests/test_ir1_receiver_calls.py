"""验证中立图按两阶段调用证据分开保留、实参和激活。"""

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
