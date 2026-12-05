"""验证中立图按两阶段调用证据分开保留、实参和激活。"""

import io
import json
import unittest
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import replace
from pathlib import Path
from subprocess import CompletedProcess
from unittest.mock import patch

from scripts.loan_kernel import checker, ir0_graph, ir1_ownership, ir1_receiver_calls as calls
from scripts.loan_kernel import receiver_differential as diff
from scripts.loan_kernel.receiver_matrix import cases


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


class ReceiverMatrixTests(unittest.TestCase):
    def test_return_moves_requires_host_and_counts_only_four_return_variants(self):
        args = ["--compiler", __file__, "--return-moves"]
        errors = io.StringIO()
        with redirect_stderr(errors), self.assertRaises(SystemExit) as error:
            calls.main(args)
        self.assertEqual(2, error.exception.code)
        self.assertIn("--return-moves requires --phase2-host", errors.getvalue())
        output = io.StringIO()
        with patch.object(diff.tdv, "v1_check", return_value={"verdict": "ACCEPT"}), \
             patch.object(diff, "_host_check", return_value={"verdict": "ACCEPT"}), redirect_stdout(output):
            self.assertEqual(1, calls.main([*args, "--phase2-host", __file__]))
        report = json.loads(output.getvalue())
        self.assertEqual((4, 4, 4), (report["expected_total"], report["total"], report["unique_sources"]))
        self.assertEqual(["L0131", "L0131", "L0135", "L0135"],
                         sorted(row["expected"]["v1_code"] for row in report["rows"]))

    def test_return_moves_preserves_earlier_conflict_or_reports_the_consumed_root(self):
        original = {case.name: case for case in cases()}
        for case in cases(return_moves=True):
            base = original[case.name.removesuffix("-return-moved")]
            operand = case.source.split(b".update(consume(")[1].split(b")")[0]
            self.assertEqual(base.source.split(b"return ")[0], case.source.split(b"return ")[0])
            self.assertEqual(operand, case.source.split(b"return ")[1].splitlines()[0])
            if base.conflict:
                self.assertEqual((base.conflict, base.primary, base.origin, base.parameter, None),
                                 (case.conflict, case.primary, case.origin, case.parameter, case.prior_move))
            else:
                self.assertEqual(("MOVE_UNAVAILABLE", None, None), (case.conflict, case.origin, case.parameter))
                self.assertEqual(operand, case.source[slice(*case.primary)])
                self.assertEqual(operand, case.source[slice(*case.prior_move)])
                self.assertLess(case.prior_move[0], case.primary[0])

    def test_return_move_requires_exact_v1_diagnostic_and_prior_move_label(self):
        case = next(c for c in cases(return_moves=True) if c.name.endswith("other-original-return-moved"))
        source = Path(case.name + ".ko")
        expected = diff._expected(case)
        self.assertEqual({"verdict": "REJECT", "code": "MOVE_UNAVAILABLE",
                          "primary": [326, 332], "prior_move": [306, 312]}, expected)

        def location(start, line, column):
            return {"source": source.name, "byte_start": start, "byte_end": start + 6,
                    "start": {"line": line, "column": column}, "end": {"line": line, "column": column + 6}}

        primary = location(326, 11, 12)
        label = {"kind": "label", "message": "value was moved here", "location": location(306, 10, 27)}
        error = {"severity": "error", "code": "L0131", "message": "use of moved value",
                 "primary": primary, "details": [label]}
        for changes in ({}, {"code": "L0135"}, {"message": "wrong"}, {"primary": label["location"]},
                        {"details": []}, {"details": [label, label]},
                        {"details": [dict(label, message="conflicting loan starts here")]},
                        {"details": [dict(label, location=primary)]}):
            result = {"verdict": "REJECT", "diagnostics": [{**error, **changes}]}
            self.assertEqual(not changes, diff._compiler_matches(result, source, case.source, expected), changes)

    def test_same_sources_keep_independent_expectations_and_original_byte_spans(self):
        matrix = list(cases())
        self.assertEqual(12, len({row.source for row in matrix}))
        self.assertEqual(8, sum(row.conflict is None for row in matrix))
        for row in matrix:
            if row.conflict:
                name = b"selected" if row.name.endswith("-renamed") else b"worker"
                self.assertEqual(name, row.source[slice(*row.primary)])
                self.assertEqual(name, row.source[slice(*row.origin)])
                self.assertLess(row.origin[0], row.primary[0])
                if row.conflict == "LOAN_CONFLICT":
                    self.assertEqual(b"own item: Counter", row.source[slice(*row.parameter)])
                else:
                    self.assertIsNone(row.parameter)
        move = next(row for row in matrix if row.name.endswith("move-same-original"))
        self.assertEqual(((306, 312), (284, 290), (170, 187)), (move.primary, move.origin, move.parameter))

    def test_host_requires_a_single_complete_record_and_valid_utf8_coordinates(self):
        source = "中文".encode()
        reject = b'{"verdict":"REJECT","code":"LOAN_CONFLICT","primary":[0,3],"origin":[3,6],"parameter":[0,6]}\n'
        activation = reject.replace(b"LOAN_CONFLICT", b"LOAN_ACTIVATION_CONFLICT")
        moved = b'{"verdict":"REJECT","code":"MOVE_UNAVAILABLE","primary":[3,6],"prior_move":[0,3]}\n'
        accept = b'{"verdict":"ACCEPT"}'
        records = [
            (reject, "REJECT"), (accept + b"\n", "ACCEPT"), (accept, "ERROR"),
            (accept + b"\x0b", "ERROR"), (accept + b"\x1c\n", "ERROR"),
            (b'{"verdict":"ERROR","verdict":"ACCEPT"}\n', "ERROR"),
            (reject.replace(b"[0,3]", b"[false,3]"), "ERROR"),
            (reject.replace(b"[0,3]", b"[0,2]"), "ERROR"),
            (reject.replace(b"[0,6]", b"null"), "ERROR"),
            (reject.replace(b"[0,6]", b"[false,6]"), "ERROR"),
            (reject.replace(b"[0,6]", b"[1,6]"), "ERROR"),
            (reject.replace(b"[0,6]", b"[0,7]"), "ERROR"),
            (activation, "ERROR"),
            (activation.replace(b',"parameter":[0,6]', b""), "REJECT"),
            (moved, "REJECT"),
            (moved.replace(b"prior_move", b"origin"), "ERROR"),
            (moved.replace(b"[0,3]", b"[0,1]"), "ERROR"),
            (accept + b"\n" + accept + b"\n", "ERROR"),
        ]
        for raw, verdict in records:
            with self.subTest(raw=raw), patch.object(
                diff.subprocess, "run", return_value=CompletedProcess([], 0, raw, b""),
            ):
                result = diff._host_check(Path("host"), Path("input.ko"), source)
                self.assertEqual(verdict, result["verdict"])

    def test_move_parameter_distinguishes_missing_evidence_from_disagreement(self):
        matrix = {case.name: case for case in cases()}

        def host(args, **kwargs):
            case = matrix[Path(args[1]).stem]
            record = {"verdict": "ACCEPT"}
            if case.conflict:
                record = {"verdict": "REJECT", "code": case.conflict,
                          "primary": case.primary, "origin": case.origin}
                if case.parameter and mode != "missing":
                    record["parameter"] = case.primary if mode == "misplaced" else case.parameter
            return CompletedProcess(args, 0, json.dumps(record).encode() + b"\n", b"")

        for mode, exit_code, status, comparable, matched in (
            ("correct", 0, "MATCH", 12, 12),
            ("missing", 2, "INCOMPLETE", 10, 10),
            ("misplaced", 1, "MISMATCH", 12, 10),
        ):
            output = io.StringIO()
            with self.subTest(mode=mode), patch.object(diff.subprocess, "run", side_effect=host), \
                 patch.object(diff.tdv, "v1_check", return_value={"verdict": "ACCEPT"}), \
                 patch.object(diff, "_compiler_matches", return_value=True), redirect_stdout(output):
                self.assertEqual(exit_code, diff.run(Path(__file__), Path(__file__)))
                report = json.loads(output.getvalue())
                self.assertEqual((status, comparable, matched),
                                 (report["status"], report["comparable"], report["matched"]))

    def test_missing_tool_preserves_other_engine_disagreement(self):
        data = io.StringIO()
        with patch.object(diff.tdv, "v1_check", return_value={"verdict": "ERROR", "reason": "missing tool"}), \
             patch.object(diff, "_host_check", return_value={"verdict": "ACCEPT"}), redirect_stdout(data):
            self.assertEqual(2, diff.run(Path(__file__), Path(__file__)))
        report = json.loads(data.getvalue())
        self.assertEqual((12, 0, 0), (report["total"], report["comparable"], report["matched"]))
        self.assertEqual(4, sum(row["host_matches"] is False for row in report["rows"]))
        self.assertTrue(all(row["v1_matches"] is None for row in report["rows"]))

    def test_matrix_requires_named_variants_with_distinct_sources(self):
        original = list(cases())
        first, second = original[:2]
        for altered in (replace(first, name=second.name), replace(first, name="spare"),
                        replace(first, source=second.source)):
            with self.subTest(name=altered.name), patch.object(diff, "cases", return_value=[altered, *original[1:]]):
                output = io.StringIO()
                with patch.object(diff.tdv, "v1_check", return_value={"verdict": "ACCEPT"}), patch.object(
                    diff, "_host_check", return_value={"verdict": "ACCEPT"},
                ), redirect_stdout(output):
                    self.assertEqual(2, diff.run(Path(__file__), Path(__file__)))
                self.assertFalse(json.loads(output.getvalue())["matrix_complete"])

    def test_host_receives_original_bytes_after_compiler_modifies_its_copy(self):
        def change_file(compiler, source, **kwargs):
            source.write_bytes(b"different compiler input after check")
            return {"verdict": "ACCEPT", "diagnostics": [{"extra": chr(0xD800)}]}

        def observe(host, source, expected):
            self.assertEqual(expected, source.read_bytes())
            return {"verdict": "ACCEPT"}

        output = io.StringIO()
        with patch.object(diff.tdv, "v1_check", side_effect=change_file), patch.object(
            diff, "_host_check", side_effect=observe,
        ), redirect_stdout(output):
            self.assertEqual(1, diff.run(Path(__file__), Path(__file__)))
        encoded = output.getvalue().encode("utf-8")
        self.assertEqual(chr(0xD800), json.loads(encoded)["rows"][0]["v1"]["diagnostics"][0]["extra"])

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
