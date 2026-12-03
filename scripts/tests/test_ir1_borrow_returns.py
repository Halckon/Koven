import contextlib
import io
import json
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

    def test_three_way_requires_all_owners_and_the_exact_arm_for_every_witness(self):
        case = "arm-local"
        source = probes.CORPUS / f"caller-{case}.ko"
        end = source.read_bytes().index(b"println(view)") + len(b"println(view)")
        accepted = {"kind": "borrow", "local": 0, "field": 0, "end": end, "verdict": "ACCEPT"}
        owners = [{"kind": "owner", "local": i, "verdict": verdict}
                  for i, verdict in enumerate(("TRANSFERRED", "RETAINED"))]
        row = {"index": 0, "status": "OK", "then": [accepted], "else": owners}
        self.assertTrue(branches.matches_rust(case, source, row))
        for changed in (dict(row, then=owners, **{"else": [accepted]}),
                        dict(row, **{"else": owners[:1]}), dict(row, then=[dict(accepted, end=end - 1)])):
            self.assertFalse(branches.matches_rust(case, source, changed))
        case = "both-use-before-move"
        source = probes.CORPUS / f"caller-{case}.ko"
        conflict = {"kind": "borrow", "local": 0, "verdict": "REJECT", "code": "L0135",
                    "primary": [529, 535], "origin": [423, 429], "parameter": [43, 56]}
        row = {"index": 2, "status": "OK", "then": [conflict], "else": [conflict]}
        self.assertTrue(branches.matches_rust(case, source, row))
        for key in ("primary", "origin", "parameter"):
            self.assertFalse(branches.matches_rust(case, source, dict(row, then=[dict(conflict, **{key: [1, 2]})])))

    def test_three_way_reports_incomplete_tools_separately_from_semantic_mismatch(self):
        # 全部引擎在各自阶段读取同一份临时快照。这里用本文件充当只读编译器身份。
        seen = []
        def observe(sources):
            seen.extend(sources)
            return "OK", [{"index": i, "status": "HOST_ERROR"} for i in range(len(sources))]
        def native(_compiler, source, **kwargs):
            self.assertIn(source, seen)
            self.assertNotEqual(source.parent, probes.CORPUS)
            self.assertEqual((probes.CORPUS / source.name).read_bytes(), source.read_bytes())
            return {"verdict": "ACCEPT", "diagnostics": []}
        with patch.object(branches.caller_rust_replay, "run", side_effect=observe), patch.object(
                branches.diff, "v1_check", side_effect=native), contextlib.redirect_stdout(io.StringIO()) as output:
            self.assertEqual(2, branches.main(["--compiler", __file__, "--rust-replay"]))
        rows = json.loads(output.getvalue())["cases"]
        self.assertEqual(4, len(rows))
        self.assertTrue(all(not row["matched"] and row["rust"]["status"] == "HOST_ERROR" for row in rows))
        with patch.object(branches, "TemporaryDirectory", side_effect=OSError("no temp")), patch.object(
                branches.caller_rust_replay, "run", side_effect=AssertionError("legacy ran cargo")), patch.object(
                branches.diff, "v1_check", return_value={"verdict": "ACCEPT", "diagnostics": []}), contextlib.redirect_stdout(io.StringIO()) as output:
            self.assertEqual(1, branches.main(["--compiler", __file__]))
        self.assertTrue(all("rust" not in row for row in json.loads(output.getvalue())["cases"]))

    def test_three_way_checks_label_roles_independently_of_display_order(self):
        case = "other-arm-move"

        def location(line, column, start, end):
            return {"source": f"caller-{case}.ko", "byte_start": start, "byte_end": end,
                    "start": {"line": line, "column": column},
                    "end": {"line": line, "column": column + end - start}}

        loan = {"kind": "label", "message": "conflicting loan starts here", "location": location(9, 30, 423, 429)}
        formal = {"kind": "label", "message": "selected parameter declared here", "location": location(2, 13, 43, 56)}
        swapped = [dict(loan, message=formal["message"]), dict(formal, message=loan["message"])]
        for labels, expected in [([formal, loan], 0), (swapped, 1), ([dict(loan, message=None), formal], 2)]:
            error = {"severity": "error", "code": "L0135", "message": "move conflicts with an active loan",
                     "primary": location(13, 17, 505, 511), "details": labels}
            with self.subTest(expected=expected), patch.dict(
                    branches.CASES, {case: branches.CASES[case]}, clear=True), patch.object(
                    branches.diff, "v1_check", return_value={"verdict": "REJECT", "diagnostics": [error]}), patch.object(
                    branches.caller_rust_replay, "run", return_value=("OK", [{"status": "OK"}])), patch.object(
                    branches, "matches_rust", return_value=True), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(0, branches.main(["--compiler", __file__]))
                self.assertEqual(expected, branches.main(["--compiler", __file__, "--rust-replay"]))

    def test_missing_owner_or_diagnostic_location_is_incomplete_even_when_other_engines_disagree(self):
        borrow = [{"kind": "borrow", "local": 0, "field": 0, "end": 1, "verdict": "ACCEPT"}]
        owners = [{"kind": "owner", "local": i, "verdict": "RETAINED"} for i in range(2)]
        position = {"line": 1, "column": 1}
        location = {"source": "wrong.ko", "start": position, "end": position, "byte_start": 0, "byte_end": 1}
        label = {"kind": "label", "location": location, "message": "wrong role"}
        error = {"severity": "error", "code": "L0135", "message": "move conflicts with an active loan",
                 "primary": location, "details": [label, label]}
        for case, other_arm, diagnostic, expected in (
            ("arm-local", owners[:1], error, 2),
            ("arm-local", owners, error, 1),
            ("other-arm-move", borrow, dict(error, primary=None), 2),
            ("other-arm-move", borrow, dict(error, details=[label]), 2),
            ("other-arm-move", borrow, dict(error, primary=dict(location, byte_end=None)), 2),
            ("other-arm-move", borrow, error, 1),
        ):
            row = {"index": 0, "status": "OK", "then": borrow, "else": other_arm}
            native = {"verdict": "REJECT", "diagnostics": [diagnostic]}
            with self.subTest(case=case, expected=expected), patch.dict(
                    branches.CASES, {case: branches.CASES[case]}, clear=True), patch.object(
                    branches.caller_rust_replay, "run", return_value=("OK", [row])), patch.object(
                    branches.diff, "v1_check", return_value=native), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(expected, branches.main(["--compiler", __file__, "--rust-replay"]))

    def test_incomplete_observations_and_valid_rust_disagreements_have_distinct_exit_codes(self):
        # 这些假观测仅用来验证 CLI 对不同结果的分类。
        rows = [{"index": i, "status": "OK", "then": [{"kind": "borrow"}],
                 "else": [{"kind": "owner"}] * 2 if fixture.call_in_then else [{"kind": "borrow"}]}
                for i, fixture in enumerate(branches.CASES.values())]
        for transport, outcomes, native, rust_matches, expected in (
            ("TIMEOUT", [], "ACCEPT", False, 2),
            ("OK", rows, "OUT_OF_SCOPE", True, 2),
            ("OK", rows, "ACCEPT", False, 1),
            ("OK", rows, "ACCEPT", True, 0),
        ):
            with self.subTest(transport=transport, native=native, rust_matches=rust_matches), patch.object(
                    branches.caller_rust_replay, "run", return_value=(transport, outcomes)), patch.object(
                    branches.diff, "v1_check", return_value={"verdict": native}), patch.object(
                    branches, "matches", return_value=native == "ACCEPT"), patch.object(
                    branches, "matches_rust", return_value=rust_matches), contextlib.redirect_stdout(io.StringIO()) as output:
                self.assertEqual(expected, branches.main(["--compiler", __file__, "--rust-replay"]))
                self.assertEqual([expected == 0] * 4, [row["matched"] for row in json.loads(output.getvalue())["cases"]])

    def test_scope_or_invalid_python_graph_cannot_be_a_semantic_disagreement(self):
        source = probes.CORPUS / "caller-arm-local.ko"
        valid = ownership.analyze(branches.build_graph("arm-local", source))
        rows = [{"index": i, "status": "OK"} for i in range(4)]
        for verdict in ("invalid-graph", "unsupported"):
            with self.subTest(verdict=verdict), patch.object(
                    branches.ownership, "analyze", return_value=replace(valid, verdict=verdict)), patch.object(
                    branches.caller_rust_replay, "run", return_value=("OK", rows)), patch.object(
                    branches.diff, "v1_check", return_value={"verdict": "ACCEPT"}), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(2, branches.main(["--compiler", __file__, "--rust-replay"]))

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
