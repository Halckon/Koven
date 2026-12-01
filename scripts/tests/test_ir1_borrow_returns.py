from dataclasses import replace
import unittest
from unittest.mock import patch

from scripts.loan_kernel import checker, ir0_graph as G, ir1_borrow_returns as probes
from scripts.loan_kernel import ir1_caller_branches as branches, ir1_ownership as ownership


class BorrowReturnTests(unittest.TestCase):
    def test_caller_branch_witnesses_keep_the_uses_and_moves_on_the_intended_edges(self):
        # 接受或拒绝可能在删掉一臂的操作后保持相同，单独核对见证图的操作与可达边。
        use = ("LoanUse", "result")
        move = ("Move", "source")
        ends = (("LoanEnd", "result"), ("LoanEnd", "source_arg"))
        for case, left, right, joined in (
            ("arm-local", (use, *ends), (move,), ()),
            ("other-arm-move", (use,), (move,), ends),
            ("both-use-before-move", (use,), (use,), (move, *ends)),
            ("join-use-after-move", (move,), (use,), (use, *ends)),
        ):
            with self.subTest(case=case):
                blocks = branches.build_graph(case, probes.CORPUS / f"caller-{case}.ko").blocks
                local_binding = case == "arm-local"
                call = blocks["then" if local_binding else "entry"].terminator
                branch = blocks["entry" if local_binding else "normal"].terminator
                self.assertEqual(("Call", "normal"), (call.kind, call.normal_bb))
                self.assertEqual(("Branch", ("then", "else")), (branch.kind, branch.targets))
                left_block = blocks["normal" if local_binding else "then"]
                self.assertEqual(("join", "join"), (left_block.terminator.target, blocks["else"].terminator.target))
                self.assertEqual("Return", blocks["join"].terminator.kind)
                for block, expected in ((left_block, left), (blocks["else"], right), (blocks["join"], joined)):
                    actual = tuple((s.kind, s.place.root if s.kind == "Move" else s.loan) for s in block.stmts
                                   if s.kind in ("Move", "LoanUse", "LoanEnd") and s.loan != "other_arg")
                    self.assertEqual(expected, actual, block.block_id)

    def test_caller_branches_distinguish_arm_local_and_outer_result_lifetimes(self):
        for case, primary in (
            ("arm-local", None), ("other-arm-move", (505, 511)),
            ("both-use-before-move", (529, 535)), ("join-use-after-move", (470, 476)),
        ):
            with self.subTest(case=case):
                graph = branches.build_graph(case, probes.CORPUS / f"caller-{case}.ko")
                result = ownership.analyze(graph)
                if primary is None:
                    self.assertEqual("accept", result.verdict)
                    self.assertFalse(result.diagnostics)
                else:
                    self.assertEqual("reject", result.verdict)
                    self.assertEqual((ownership.OwnershipDiagnostic(
                        "LOAN_CONFLICT", "source", G.Span(*primary), G.Span(423, 429),
                    ),), result.diagnostics)

    def test_caller_can_end_each_arm_after_its_own_last_use(self):
        case = "both-use-before-move"
        source = probes.CORPUS / f"caller-{case}.ko"
        graph = branches.build_graph(case, source)
        blocks = graph.blocks.copy()
        join = blocks["join"]
        move, result_end, source_end = join.stmts
        # 两臂都在最后使用后交还权限，合流后的消费才有充分证据。
        for name, line in (("then", 11), ("else", 13)):
            arm = blocks[name]
            use, = arm.stmts
            at = probes._span(source, line, b")", b"println(view")
            blocks[name] = replace(arm, stmts=(use, replace(result_end, span=at), replace(source_end, span=at)))
        blocks["join"] = replace(join, stmts=(move,))
        self.assertEqual("accept", ownership.analyze(replace(graph, blocks=blocks)).verdict)

    def test_one_early_end_invalidates_a_later_use_at_the_join(self):
        case = "join-use-after-move"
        source = probes.CORPUS / f"caller-{case}.ko"
        graph = branches.build_graph(case, source)
        arm = graph.blocks["then"]
        move, = arm.stmts
        _, result_end, source_end = graph.blocks["join"].stmts
        at = probes._span(source, 10, b"{")
        early = replace(arm, stmts=(replace(result_end, span=at), replace(source_end, span=at), move))
        result = ownership.analyze(replace(graph, blocks={**graph.blocks, "then": early}))
        self.assertEqual("invalid-graph", result.verdict)
        self.assertIn("LoanUse", result.detail)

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
