"""验证由中立语料输入的整值独占调用借用。"""

from dataclasses import replace
import unittest
from unittest.mock import patch

from scripts.loan_kernel import checker, ir0_graph, ir1_exclusive_calls as calls, ir1_ownership


class ExclusiveCallTests(unittest.TestCase):
    def test_var_and_val_are_supplied_by_the_neutral_input(self):
        for case, verdict, code, operand in (
            ("exclusive-call-distinct-owner", "accept", None, None),
            ("exclusive-call-immutable-owner", "reject", "LOAN_IMMUTABLE", b"&original"),
            ("exclusive-call-overlapping-owner", "reject", "LOAN_CONFLICT", b"original"),
        ):
            with self.subTest(case=case), patch.object(checker, "check", side_effect=AssertionError("old checker")):
                source = calls.CORPUS / f"{case}.ko"
                graph = calls.build_fixture(source, calls.FIXTURES[case])
                self.assertEqual([], ir0_graph.verify_structure(graph))
                result = ir1_ownership.analyze(graph)
                self.assertEqual(verdict, result.verdict)
                if code is None:
                    self.assertEqual((), result.diagnostics)
                    continue
                diagnostic, = result.diagnostics
                self.assertEqual(code, diagnostic.code)
                raw = source.read_bytes()
                self.assertEqual(operand, raw[diagnostic.span.start:diagnostic.span.end])
                if code == "LOAN_CONFLICT":
                    conflict = diagnostic.conflict_span
                    self.assertEqual(b"&original", raw[conflict.start:conflict.end])

    def test_mutability_comes_from_the_input_and_not_source_spelling(self):
        case = "exclusive-call-distinct-owner"
        source = calls.CORPUS / f"{case}.ko"
        immutable = replace(calls.FIXTURES[case], mutability="Val")
        graph = calls.build_fixture(source, immutable)
        self.assertEqual("Val", graph.locals["original"].mutability)
        result = ir1_ownership.analyze(graph)
        self.assertEqual("reject", result.verdict)
        diagnostic, = result.diagnostics
        self.assertEqual("LOAN_IMMUTABLE", diagnostic.code)

    def test_selected_parameter_modes_come_from_the_input(self):
        case = "exclusive-call-overlapping-owner"
        source = calls.CORPUS / f"{case}.ko"
        shared = replace(calls.FIXTURES[case], parameter_modes=("borrow", "borrow"))
        graph = calls.build_fixture(source, shared)
        self.assertEqual("accept", ir1_ownership.analyze(graph).verdict)

    def test_immutable_root_diagnostic_must_point_to_the_binding_as_well_as_ampersand(self):
        case = "exclusive-call-immutable-owner"
        source = calls.CORPUS / f"{case}.ko"
        diagnostic = {
            "severity": "error", "code": "L0134",
            "primary": {"source": source.name, "start": {"line": 8, "column": 13},
                        "end": {"line": 8, "column": 14}, "byte_start": 201, "byte_end": 202},
            "details": [{"kind": "label", "location": {
                "source": source.name, "start": {"line": 6, "column": 9},
                "end": {"line": 6, "column": 17}, "byte_start": 134, "byte_end": 142,
            }}],
        }
        report = {"verdict": "REJECT", "diagnostics": [diagnostic]}
        self.assertTrue(calls._matches_compiler(source, calls.FIXTURES[case], report))
        diagnostic["details"] = []
        self.assertFalse(calls._matches_compiler(source, calls.FIXTURES[case], report))
