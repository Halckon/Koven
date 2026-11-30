from dataclasses import replace
import unittest
from unittest.mock import patch

from scripts.loan_kernel import checker, ir1_borrow_returns as probes, ir1_ownership as ownership


class BorrowReturnTests(unittest.TestCase):
    def test_neutral_inputs_are_checked_without_the_old_checker(self):
        for name, fixture in probes.FIXTURES.items():
            with self.subTest(name=name), patch.object(checker, "check", side_effect=AssertionError("old checker")):
                source = probes.CORPUS / f"{name}.ko"
                result = probes.analyze_fixture(source, fixture)
                self.assertTrue(probes.matches_graph(source, fixture, result), result)

    def test_declared_and_returned_origin_are_independent_inputs(self):
        source = probes.CORPUS / "borrow-return-ends-after-use.ko"
        callee = probes.build_callee(source, probes.FIXTURES[source.stem])
        term = callee.blocks["entry"].terminator
        term = replace(term, return_place=replace(term.return_place, root="second"))
        changed = replace(callee, blocks={"entry": replace(callee.blocks["entry"], terminator=term)})
        result = ownership.analyze(changed)
        self.assertEqual("reject", result.verdict, result)
        self.assertEqual("RETURN_ORIGIN_MISMATCH", result.diagnostics[0].code)

    def test_return_uses_the_resolved_field_identity(self):
        source = probes.CORPUS / "borrow-return-ends-after-use.ko"
        callee = probes.build_callee(source, probes.FIXTURES[source.stem])
        entry = callee.blocks["entry"]
        term = entry.terminator
        term = replace(term, return_place=replace(term.return_place, projections=("id²",)))
        changed = replace(callee, blocks={"entry": replace(entry, terminator=term)})
        self.assertEqual("accept", ownership.analyze(changed).verdict)

    def test_result_on_normal_edge_cannot_be_rebound_to_another_argument(self):
        source = probes.CORPUS / "borrow-return-ends-after-use.ko"
        fixture = probes.FIXTURES[source.stem]
        caller = probes.build_caller(source, fixture, probes.build_callee(source, fixture))
        after = caller.blocks["normal"]
        result, *tail = after.stmts
        for changed in (replace(result, parent_loan="other_arg", place=replace(result.place, root="other")),
                        replace(result, place=replace(result.place, projections=("unrelated_field",)))):
            with self.subTest(changed=changed):
                graph = replace(caller, blocks={**caller.blocks, "normal": replace(after, stmts=(changed, *tail))})
                self.assertEqual("invalid-graph", ownership.analyze(graph).verdict)

    def test_ending_result_before_its_last_use_is_a_bad_graph(self):
        source = probes.CORPUS / "borrow-return-ends-after-use.ko"
        fixture = probes.FIXTURES[source.stem]
        caller = probes.build_caller(source, fixture, probes.build_callee(source, fixture))
        after = caller.blocks["normal"]
        begin, other_end, *tail = after.stmts
        use, = (op for op in tail if op.kind == "LoanUse")
        early, late = tuple(op for op in tail if op.kind == "LoanEnd")
        moved = (begin, other_end, early, late, *(op for op in tail if op not in (early, late)))
        graph = replace(caller, blocks={**caller.blocks, "normal": replace(after, stmts=moved)})
        result = ownership.analyze(graph)
        self.assertEqual("invalid-graph", result.verdict)
        self.assertIn(use.kind, result.detail)

    def test_unrelated_argument_must_end_on_the_normal_edge_before_user_operations(self):
        source = probes.CORPUS / "borrow-return-ends-after-use.ko"
        fixture = probes.FIXTURES[source.stem]
        caller = probes.build_caller(source, fixture, probes.build_callee(source, fixture))
        after = caller.blocks["normal"]
        begin, unrelated_end, move, *tail = after.stmts
        changed = replace(after, stmts=(begin, move, unrelated_end, *tail))
        graph = replace(caller, blocks={**caller.blocks, "normal": changed})
        result = ownership.analyze(graph)
        self.assertEqual("invalid-graph", result.verdict, result)
        self.assertIn("正常返回边", result.detail)

        entry = caller.blocks["entry"]
        call = entry.terminator.borrow_result
        shortened = replace(call, argument_loans=call.argument_loans[:1])
        omitted = replace(entry, terminator=replace(entry.terminator, borrow_result=shortened))
        result = ownership.analyze(replace(graph, blocks={**graph.blocks, "entry": omitted}))
        self.assertEqual("invalid-graph", result.verdict, result)
        self.assertIn("实参映射", result.detail)
