"""整值移动差分协议的边界，不依赖宿主安装 Rust 编译器。"""

import contextlib
from dataclasses import replace
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from scripts.loan_kernel import checker, ir0_graph, ir1_straight_line, kernel_differential as differential


def mutate_statements(case, transform):
    source = (differential.CORPUS / f"{case}.lk").read_text(encoding="utf-8")
    built = ir1_straight_line.build_graphs(source)
    graph = built.graphs["transfer"]
    blocks = {name: replace(block, stmts=transform(block.stmts)) for name, block in graph.blocks.items()}
    return replace(built, graphs={"transfer": replace(graph, blocks=blocks)})


class KernelDifferential(unittest.TestCase):
    def test_prototype_consumes_the_selected_owner(self):
        clean = differential.prototype_check(differential.CORPUS / "move-to-local.lk")
        invalid = differential.prototype_check(differential.CORPUS / "use-after-move.lk")
        self.assertEqual(clean, {"verdict": "ACCEPT", "diagnostics": []})
        self.assertEqual(invalid["verdict"], "REJECT")
        self.assertEqual([(d["rule"], d["line"]) for d in invalid["diagnostics"]], [("K8", 6)])

    def test_prototype_exception_is_an_adapter_error(self):
        source = differential.CORPUS / "move-to-local.lk"
        with patch.object(checker, "check", side_effect=RuntimeError("prototype failed")):
            self.assertEqual(differential.prototype_check(source), {
                "verdict": "ERROR", "reason": "RuntimeError: prototype failed",
            })

    def test_graph_control_flow_verdicts_are_independent_of_the_reference_checker(self):
        for accepted_case, rejected_case in (
            ("move-other-owner-before-join", "use-after-conditional-move"),
            ("fresh-owner-on-loop-backedge", "use-after-loop-backedge"),
        ):
            with self.subTest(case=rejected_case):
                with (
                    patch.object(checker, "check", side_effect=AssertionError("old verdict")),
                    patch.object(checker, "Checker", side_effect=AssertionError("old checker")),
                    patch.object(checker.DP, "Verifier", side_effect=AssertionError("old drop")),
                    patch.object(ir0_graph, "verify_ir2_invariants", side_effect=AssertionError("graph drop")),
                ):
                    clean = differential.graph_check(differential.CORPUS / f"{accepted_case}.lk")
                    source = differential.CORPUS / f"{rejected_case}.lk"
                    invalid = differential.graph_check(source)

                self.assertEqual(clean, {"verdict": "ACCEPT", "diagnostics": []})
                self.assertEqual(invalid["verdict"], "REJECT")
                self.assertEqual(1, len(invalid["diagnostics"]))
                diagnostic = invalid["diagnostics"][0]
                self.assertEqual("MOVE_UNAVAILABLE", diagnostic["code"])
                self.assertEqual("original", diagnostic["local"])
                raw = source.read_bytes()
                self.assertEqual(raw.rindex(b"move original"), diagnostic["byte_start"])
                self.assertEqual(b"move original", raw[diagnostic["byte_start"]:diagnostic["byte_end"]])

    def test_graph_wrong_anchor_fails_even_when_all_three_verdicts_match(self):
        v1 = {"verdict": "REJECT", "diagnostics": [{
            "severity": "error", "code": "L0131", "primary": {
                "source": "use-after-conditional-move.ko", "start": {"line": 9, "column": 12},
                "end": {"line": 9, "column": 20}, "byte_start": 194, "byte_end": 202,
            },
        }]}
        source = differential.CORPUS / "use-after-conditional-move.lk"
        graph = differential.graph_check(source)
        self.assertEqual("REJECT", graph["verdict"])
        with patch.object(differential, "v1_check", return_value=v1):
            self.assertTrue(differential.compare_case("use-after-conditional-move", Path("kovenc"))["matched"])
            # 仍指向正确的变量和操作，但锚点误用了分支内更早的移动。
            diagnostic = graph["diagnostics"][0]
            diagnostic["byte_start"] = source.read_bytes().index(b"move original")
            diagnostic["byte_end"] = diagnostic["byte_start"] + len(b"move original")
            with patch.object(differential, "graph_check", return_value=graph):
                mismatch = differential.compare_case("use-after-conditional-move", Path("kovenc"))

        self.assertTrue(mismatch["d1_match"])
        self.assertFalse(mismatch["d2_match"])
        self.assertFalse(mismatch["matched"])
        self.assertEqual("diagnostic_mismatch", mismatch["comparison_status"])

    def test_shared_call_compares_the_conflicting_move_and_loan_start(self):
        case = "move-during-shared-call"
        source = differential.CORPUS / f"{case}.lk"
        raw = source.read_bytes()
        graph = differential.graph_check(source)
        start = raw.index(b"move original")
        loan = raw.index(b"&original")
        self.assertEqual(graph, {"verdict": "REJECT", "diagnostics": [{
            "code": "LOAN_CONFLICT", "local": "original", "byte_start": start,
            "byte_end": start + len(b"move original"),
            "conflict_span": {"byte_start": loan, "byte_end": loan + len(b"&original")},
        }]})
        v1 = {"verdict": "REJECT", "diagnostics": [{
            "severity": "error", "code": "L0135", "primary": {
                "source": f"{case}.ko", "start": {"line": 8, "column": 23},
                "end": {"line": 8, "column": 31}, "byte_start": 209, "byte_end": 217,
            },
            "details": [{"kind": "label", "location": {
                "source": f"{case}.ko", "start": {"line": 8, "column": 13},
                "end": {"line": 8, "column": 21}, "byte_start": 199, "byte_end": 207,
            }}],
        }]}
        with patch.object(differential, "v1_check", return_value=v1):
            self.assertTrue(differential.compare_case(case, Path("kovenc"))["matched"])
            primary = v1["diagnostics"][0]["primary"]
            label = v1["diagnostics"][0]["details"][0]
            with patch.dict(label, location=primary):
                self.assertFalse(differential.compare_case(case, Path("kovenc"))["d2_match"])
            graph["diagnostics"][0]["conflict_span"] = {
                "byte_start": start, "byte_end": start + len(b"move original"),
            }
            with patch.object(differential, "graph_check", return_value=graph):
                mismatch = differential.compare_case(case, Path("kovenc"))
            self.assertTrue(mismatch["d1_match"])
            self.assertFalse(mismatch["d2_match"])

    def test_field_loan_blocks_the_owning_root_but_leaves_other_roots_available(self):
        positive = differential.CORPUS / "move-after-field-borrow-call.lk"
        negative = differential.CORPUS / "move-during-field-borrow-call.lk"
        with patch.object(checker, "check", side_effect=AssertionError("old verdict")):
            self.assertEqual({"verdict": "ACCEPT", "diagnostics": []}, differential.graph_check(positive))
            result = differential.graph_check(negative)

        self.assertEqual("REJECT", result["verdict"])
        diagnostic, = result["diagnostics"]
        self.assertEqual(("LOAN_CONFLICT", "original"), (diagnostic["code"], diagnostic["local"]))
        raw = negative.read_bytes()
        self.assertEqual(b"move original", raw[diagnostic["byte_start"]:diagnostic["byte_end"]])
        span = diagnostic["conflict_span"]
        self.assertEqual(b"&original.id", raw[span["byte_start"]:span["byte_end"]])

    def test_field_loan_uses_the_resolved_name_even_when_it_is_not_a_python_identifier(self):
        for case, verdict in (("move-after-field-borrow-call", "ACCEPT"),
                              ("move-during-field-borrow-call", "REJECT")):
            with self.subTest(case=case), tempfile.TemporaryDirectory() as directory:
                fixture = differential.CORPUS / f"{case}.lk"
                source = Path(directory) / fixture.name
                source.write_text(fixture.read_text(encoding="utf-8")
                                  .replace("Resource(id:", "Resource(id²:")
                                  .replace("original.id", "original.id²"), encoding="utf-8")
                self.assertEqual(verdict, differential.prototype_check(source)["verdict"])
                with patch.object(checker, "check", side_effect=AssertionError("old verdict")):
                    result = differential.graph_check(source)
                self.assertEqual(verdict, result["verdict"], result)
                if verdict == "REJECT":
                    diagnostic, = result["diagnostics"]
                    self.assertEqual("LOAN_CONFLICT", diagnostic["code"])
                    span = diagnostic["conflict_span"]
                    self.assertEqual("&original.id²".encode(), source.read_bytes()[span["byte_start"]:span["byte_end"]])

    def test_field_borrow_builder_rejects_tokens_that_are_not_field_names(self):
        fixture = differential.CORPUS / "move-after-field-borrow-call.lk"
        original = fixture.read_text(encoding="utf-8")
        for field in ("0", "*"):
            with self.subTest(field=field):
                source = original.replace("Resource(id:", f"Resource({field}:").replace("original.id", f"original.{field}")
                result = ir1_straight_line.build_graphs(source)
                self.assertFalse(result.graphs)
                self.assertIn("字段名", result.unsupported["transfer"])

    def test_missing_loan_end_excludes_the_damaged_graph_from_the_comparison(self):
        case = "move-after-field-borrow-call"
        built = mutate_statements(case, lambda stmts: tuple(stmt for stmt in stmts if stmt.kind != "LoanEnd"))
        with (
            patch.object(ir1_straight_line, "build_graphs", return_value=built),
            patch.object(differential, "v1_check", return_value={"verdict": "ACCEPT", "diagnostics": []}),
        ):
            result = differential.compare_case(case, Path("kovenc"))

        self.assertEqual("INVALID_GRAPH", result["graph"]["verdict"])
        self.assertEqual("ACCEPT", result["prototype"]["verdict"])
        self.assertFalse(result["d1_compared"])
        self.assertFalse(result["matched"])
        self.assertEqual("not_compared", result["comparison_status"])
        self.assertEqual({"graph": "INVALID_GRAPH"}, result["uncompared_by"])

    def test_loan_on_the_wrong_owner_cannot_hide_the_reference_rejection(self):
        case = "move-during-field-borrow-call"

        def loan_on_other_owner(stmts):
            return tuple(
                replace(stmt, place=replace(stmt.place, root="unrelated")) if stmt.kind == "LoanBegin" else stmt
                for stmt in stmts
            )

        built = mutate_statements(case, loan_on_other_owner)
        with (
            patch.object(ir1_straight_line, "build_graphs", return_value=built),
            patch.object(differential, "v1_check", return_value={"verdict": "REJECT", "diagnostics": []}),
        ):
            result = differential.compare_case(case, Path("kovenc"))

        self.assertEqual("ACCEPT", result["graph"]["verdict"])
        self.assertEqual("REJECT", result["prototype"]["verdict"])
        self.assertTrue(result["d1_compared"])
        self.assertFalse(result["matched"])
        self.assertEqual("verdict_mismatch", result["comparison_status"])
        self.assertEqual({}, result["uncompared_by"])

    def test_ledger_counts_cases_and_distinguishes_each_engine_failure(self):
        cases = (
            "move-to-local", "move-other-owner-before-join", "fresh-owner-on-loop-backedge",
            "move-after-field-borrow-call", "move-after-shared-call",
        )
        accepted = {"verdict": "ACCEPT", "diagnostics": []}
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(differential, "CASES", cases),
            patch.object(differential, "v1_check", side_effect=[
                accepted, accepted, accepted, {"verdict": "ERROR"}, {"verdict": "TIMEOUT"},
            ]),
            patch.object(differential, "prototype_check", side_effect=[
                accepted, accepted, {"verdict": "OUT_OF_SCOPE"}, accepted, accepted,
            ]),
            patch.object(differential, "graph_check", side_effect=[
                accepted, {"verdict": "INVALID_GRAPH"}, accepted, {"verdict": "INVALID_GRAPH"}, accepted,
            ]),
            contextlib.redirect_stdout(io.StringIO()) as stdout,
        ):
            dummy_compiler = Path(directory) / "kovenc"
            dummy_compiler.write_text("fake compiler byte identity", encoding="utf-8")
            status = differential.main(["--compiler", str(dummy_compiler)])

        report = json.loads(stdout.getvalue())
        self.assertEqual(status, 1)
        self.assertEqual(4, report["schema_version"])
        self.assertEqual(
            {"compared_fields": ["rule", "line"], "cause_verified": False},
            report["d2_scope"]["prototype"],
        )
        self.assertEqual({
            "applicable": 5, "compared": 1, "not_compared": 4, "diagnostics_compared": 0, "matched": 1,
            "unmatched": 4, "comparison_outcomes": {"matched": 1, "not_compared": 4},
            "engine_outcomes": {
                "v1": {"ACCEPT": 3, "ERROR": 1, "TIMEOUT": 1},
                "prototype": {"ACCEPT": 4, "OUT_OF_SCOPE": 1},
                "graph": {"ACCEPT": 3, "INVALID_GRAPH": 2},
            },
        }, report["summary"])
        self.assertEqual({"v1": "ERROR", "graph": "INVALID_GRAPH"}, report["cases"][3]["uncompared_by"])

    def test_nonownership_rejection_and_process_failures_are_not_phase_three_rejections(self):
        source = differential.CORPUS / "use-after-move.ko"
        out_of_scope = json.dumps({
            "schema": "koven.diagnostic", "version": 1, "severity": "error", "code": "L0080",
        })
        warning = json.dumps({
            "schema": "koven.diagnostic", "version": 1, "severity": "warning", "code": "L0206",
        })
        outcomes = [
            (1, out_of_scope, "OUT_OF_SCOPE"),
            (1, json.dumps({**json.loads(out_of_scope), "version": True}), "ERROR"),
            (1, json.dumps({**json.loads(out_of_scope), "version": 1.0}), "ERROR"),
            (1, warning, "OUT_OF_SCOPE"),
            (0, warning, "ERROR"),
            (1, "invalid json", "ERROR"),
            (1, "", "ERROR"),
            (2, "error: check failed", "ERROR"),
            (-9, "", "ERROR"),
        ]
        for status, stderr, expected in outcomes:
            with self.subTest(status=status, stderr=stderr), patch.object(
                subprocess, "run", return_value=subprocess.CompletedProcess([], status, b"", stderr.encode("utf-8")),
            ):
                self.assertEqual(differential.v1_check(Path("kovenc"), source)["verdict"], expected)
        with patch.object(subprocess, "run", side_effect=subprocess.TimeoutExpired("kovenc", 30)):
            self.assertEqual(differential.v1_check(Path("kovenc"), source)["verdict"], "TIMEOUT")

    def test_json_lines_preserves_unicode_separators_inside_diagnostic_filenames(self):
        source = Path("owner\u0085\u2028\u2029.ko")
        error = {
            "schema": "koven.diagnostic", "version": 1, "severity": "error", "code": "L0131",
            "primary": {"source": source.name},
        }
        warning = {**error, "severity": "warning", "code": "L0206"}
        records = [warning, error]
        lines = [json.dumps(record, ensure_ascii=False) for record in records]
        for stderr in ("\n".join(lines), "\r\n".join(lines) + "\r\n"):
            with self.subTest(stderr=stderr), patch.object(
                subprocess, "run", return_value=subprocess.CompletedProcess([], 1, b"", stderr.encode("utf-8")),
            ):
                self.assertEqual({"verdict": "REJECT", "diagnostics": records},
                                 differential.v1_check(Path("kovenc"), source))
        frames = [line.encode("utf-8") for line in lines]
        for separator in (b"\n\n", b"\r", "\u2028".encode("utf-8")):
            with self.subTest(separator=separator), patch.object(
                subprocess, "run", return_value=subprocess.CompletedProcess([], 1, b"", separator.join(frames)),
            ):
                self.assertEqual("ERROR", differential.v1_check(Path("kovenc"), source)["verdict"])

    def test_invalid_utf8_inside_a_json_string_is_a_protocol_error(self):
        record = b'{"schema":"koven.diagnostic","version":1,"severity":"error","code":"L0131","message":"bad\xff"}'
        with patch.object(subprocess, "run", return_value=subprocess.CompletedProcess([], 1, b"", record)):
            self.assertEqual("ERROR", differential.v1_check(Path("kovenc"), Path("owner.ko"))["verdict"])

    def test_duplicate_diagnostic_keys_are_protocol_errors_at_every_depth(self):
        header = b'{"schema":"koven.diagnostic","version":1,"severity":"error","code":"L0131"'
        for extra in (
            b',"code":"L0080"',
            b',"code":"L0131"',
            br',"\u0063ode":"L0131"',
            b',"primary":{"byte_start":4,"byte_start":7}',
            b',"details":[{"kind":"label","location":{"source":"a.ko","source":"b.ko"}}]',
        ):
            stderr = header + b'}\n' + header + extra + b'}'
            with self.subTest(extra=extra), patch.object(
                subprocess, "run", return_value=subprocess.CompletedProcess([], 1, b"", stderr),
            ):
                self.assertEqual("ERROR", differential.v1_check(Path("kovenc"), Path("owner.ko"))["verdict"])

    def test_key_uniqueness_is_local_to_each_json_object(self):
        self.assertEqual([{"start": 1}, {"start": 2}], differential.load_unique_json(b'[{"start":1},{"start":2}]'))

    def test_compiler_revision_changes_only_the_compiler_label(self):
        accepted = {"verdict": "ACCEPT", "diagnostics": []}
        revision = "7c90d95cd58c89404e4cf23fe7753bf3974709dd"
        with tempfile.TemporaryDirectory() as directory, patch.object(differential, "v1_check", return_value=accepted):
            compiler = Path(directory) / "kovenc"
            compiler.write_bytes(b"test compiler")
            args = ["--compiler", str(compiler), "--case", "move-to-local"]
            with contextlib.redirect_stdout(io.StringIO()) as stdout:
                self.assertEqual(0, differential.main(args))
            original = json.loads(stdout.getvalue())
            with contextlib.redirect_stdout(io.StringIO()) as stdout:
                self.assertEqual(0, differential.main([*args, "--compiler-revision", revision]))
            rotated = json.loads(stdout.getvalue())
        self.assertEqual(differential.V1_REVISION, original["v1"]["target_source_revision"])
        original["v1"]["target_source_revision"] = revision
        self.assertEqual(original, rotated)

    def test_compiler_revision_requires_a_full_commit_before_replay(self):
        with (patch.object(differential, "compare_case") as compare,
              contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as raised):
            differential.main(["--compiler", "kovenc", "--compiler-revision", "baseline-tag"])
        self.assertEqual(2, raised.exception.code)
        compare.assert_not_called()

    def test_another_probe_can_explicitly_select_exclusive_borrow_diagnostics(self):
        source = differential.CORPUS / "use-after-move.ko"
        diagnostic = {"schema": "koven.diagnostic", "version": 1, "severity": "error", "code": "L0134"}
        with patch.object(subprocess, "run", return_value=subprocess.CompletedProcess(
            [], 1, b"", json.dumps(diagnostic).encode("utf-8"),
        )):
            self.assertEqual("OUT_OF_SCOPE", differential.v1_check(Path("kovenc"), source)["verdict"])
            result = differential.v1_check(Path("kovenc"), source, ownership_codes=("L0134", "L0135"))
        self.assertEqual({"verdict": "REJECT", "diagnostics": [diagnostic]}, result)

    def test_builder_structure_failure_and_tool_error_have_distinct_verdicts(self):
        source = differential.CORPUS / "move-after-shared-call.lk"
        for error, verdict in (
            (ir1_straight_line.InvalidGraph("dangling block"), "INVALID_GRAPH"),
            (ValueError("adapter failed"), "ERROR"),
        ):
            with self.subTest(verdict=verdict), patch.object(ir1_straight_line, "build_graphs", side_effect=error):
                self.assertEqual(verdict, differential.graph_check(source)["verdict"])

    def test_correct_verdict_with_the_wrong_primary_source_anchor_fails(self):
        diagnostics = [{
            "severity": "error", "code": "L0131", "primary": {
                "source": "use-after-move.ko", "start": {"line": 6, "column": 12},
                "end": {"line": 6, "column": 20}, "byte_start": 123, "byte_end": 131,
            },
        }]
        with patch.object(differential, "v1_check", return_value={"verdict": "REJECT", "diagnostics": diagnostics}):
            self.assertTrue(differential.compare_case("use-after-move", Path("kovenc"))["matched"])
            diagnostics[0]["primary"]["source"] = "different-file.ko"
            mismatch = differential.compare_case("use-after-move", Path("kovenc"))
            self.assertTrue(mismatch["d1_match"])
            self.assertFalse(mismatch["d2_match"])
            self.assertFalse(mismatch["matched"])

    def test_v1_anchor_preserves_unicode_scalar_columns_and_utf8_byte_offsets(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "unicode.ko"
            source.write_bytes("é\r\n🚀\tmove élan\n".encode("utf-8"))
            token = "élan".encode("utf-8")
            location = {
                "source": source.name, "start": {"line": 2, "column": 8},
                "end": {"line": 2, "column": 12}, "byte_start": 14, "byte_end": 19,
            }
            self.assertTrue(differential.matches_v1_location(location, source, 2, token, b"move "))
            # JSON 的整数、布尔和浮点是不同的线协议值，即使 Python 的 == 会接受等值替换。
            for key in ("byte_start", "byte_end"):
                malformed = {**location, key: float(location[key])}
                self.assertFalse(differential.matches_v1_location(malformed, source, 2, token, b"move "))
            for key in ("start", "end"):
                for axis in ("line", "column"):
                    malformed = {**location, key: {**location[key], axis: float(location[key][axis])}}
                    self.assertFalse(differential.matches_v1_location(malformed, source, 2, token, b"move "))
            wrong_column = {**location, "end": {"line": 2, "column": 13}}
            self.assertFalse(differential.matches_v1_location(wrong_column, source, 2, token, b"move "))
            wrong_byte_end = {**location, "byte_end": 18}
            self.assertFalse(differential.matches_v1_location(wrong_byte_end, source, 2, token, b"move "))

    def test_koven_lone_cr_in_a_block_comment_stays_on_the_same_source_line(self):
        fixture = differential.CORPUS / "field-move-read-after-consume.ko"
        raw = fixture.read_bytes().replace(b"number(pair.second)", "/*甲\r乙*/ number(pair.second)".encode())
        for eol, start in ((b"\n", 246), (b"\r\n", 252)):
            with self.subTest(eol=eol), tempfile.TemporaryDirectory() as directory:
                source = Path(directory) / fixture.name
                source.write_bytes(raw.replace(b"\n", eol))
                location = {"source": source.name, "start": {"line": 7, "column": 25},
                            "end": {"line": 7, "column": 31}, "byte_start": start, "byte_end": start + 6}
                self.assertTrue(differential.matches_v1_location(location, source, 7, b"second", b"pair."))
                # 把注释中的 CR 当换行会伪造第 8 行的诊断，即使字节范围仍然正确。
                wrong = {**location, "start": {"line": 8, "column": 17}, "end": {"line": 8, "column": 23}}
                self.assertFalse(differential.matches_v1_location(wrong, source, 8, b"second", b"pair."))

    def test_cr_only_reference_input_keeps_its_diagnostic_line_and_raw_graph_offset(self):
        case = "use-after-move"
        location = {"source": f"{case}.ko", "start": {"line": 6, "column": 12},
                    "end": {"line": 6, "column": 20}, "byte_start": 123, "byte_end": 131}
        v1 = {"verdict": "REJECT", "diagnostics": [{"severity": "error", "code": "L0131", "primary": location}]}
        with tempfile.TemporaryDirectory() as directory:
            corpus = Path(directory)
            (corpus / location["source"]).write_bytes((differential.CORPUS / location["source"]).read_bytes())
            raw = (differential.CORPUS / f"{case}.lk").read_bytes().replace(b"\n", b"\r")
            (corpus / f"{case}.lk").write_bytes(raw)
            with patch.object(differential, "CORPUS", corpus), patch.object(differential, "v1_check", return_value=v1):
                report = differential.compare_case(case, Path("unused-kovenc"))
        self.assertTrue(report["matched"], report["comparison_status"])
        self.assertEqual(6, report["prototype"]["diagnostics"][0]["line"])
        self.assertEqual(raw.rindex(b"move original"), report["graph"]["diagnostics"][0]["byte_start"])

    def test_disagreeing_verdicts_are_distinct_from_agreement_against_the_expectation(self):
        accepted = {"verdict": "ACCEPT", "diagnostics": []}
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(differential, "v1_check", return_value=accepted),
            patch.object(differential, "prototype_check", return_value=accepted),
        ):
            dummy_compiler = Path(directory) / "kovenc"
            dummy_compiler.write_text("fake compiler byte identity", encoding="utf-8")
            args = ["--compiler", str(dummy_compiler), "--case", "use-after-move"]
            with contextlib.redirect_stdout(io.StringIO()) as stdout:
                disagreement_status = differential.main(args)
            disagreement = json.loads(stdout.getvalue())
            with (
                patch.object(differential, "graph_check", return_value=accepted),
                contextlib.redirect_stdout(io.StringIO()) as stdout,
            ):
                agreement_status = differential.main(args)
            agreement = json.loads(stdout.getvalue())

        for exit_status, report, comparison, graph_verdict in (
            (disagreement_status, disagreement, "verdict_mismatch", "REJECT"),
            (agreement_status, agreement, "expectation_mismatch", "ACCEPT"),
        ):
            with self.subTest(comparison=comparison):
                self.assertEqual(1, exit_status)
                self.assertEqual(comparison, report["cases"][0]["comparison_status"])
                self.assertEqual(report["summary"], {
                    "applicable": 1, "compared": 1, "not_compared": 0, "diagnostics_compared": 0, "matched": 0,
                    "unmatched": 1, "comparison_outcomes": {comparison: 1},
                    "engine_outcomes": {"v1": {"ACCEPT": 1}, "prototype": {"ACCEPT": 1}, "graph": {graph_verdict: 1}},
                })
                self.assertEqual(report["v2"], {"status": "not_implemented"})
