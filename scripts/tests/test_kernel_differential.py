"""整值移动差分协议的边界，不依赖宿主安装 Rust 编译器。"""

import contextlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from scripts.loan_kernel import checker, ir0_graph, kernel_differential as differential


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
            (1, warning, "OUT_OF_SCOPE"),
            (0, warning, "ERROR"),
            (1, "invalid json", "ERROR"),
            (1, "", "ERROR"),
            (2, "error: check failed", "ERROR"),
            (-9, "", "ERROR"),
        ]
        for status, stderr, expected in outcomes:
            with self.subTest(status=status, stderr=stderr), patch.object(
                subprocess, "run", return_value=subprocess.CompletedProcess([], status, "", stderr),
            ):
                self.assertEqual(differential.v1_check(Path("kovenc"), source)["verdict"], expected)
        with patch.object(subprocess, "run", side_effect=subprocess.TimeoutExpired("kovenc", 30)):
            self.assertEqual(differential.v1_check(Path("kovenc"), source)["verdict"], "TIMEOUT")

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

    def test_shared_wrong_verdict_fails_against_the_guide_expectation(self):
        with (
            tempfile.TemporaryDirectory() as directory,
            patch.object(differential, "v1_check", return_value={"verdict": "ACCEPT", "diagnostics": []}),
            patch.object(differential, "prototype_check", return_value={"verdict": "ACCEPT", "diagnostics": []}),
            contextlib.redirect_stdout(io.StringIO()) as stdout,
        ):
            dummy_compiler = Path(directory) / "kovenc"
            dummy_compiler.write_text("fake compiler byte identity", encoding="utf-8")
            status = differential.main(["--compiler", str(dummy_compiler), "--case", "use-after-move"])
        report = json.loads(stdout.getvalue())
        self.assertEqual(status, 1)
        self.assertEqual(report["summary"], {
            "applicable": 1, "compared": 1, "diagnostics_compared": 0, "matched": 0, "unmatched": 1,
        })
        self.assertEqual(report["v2"], {"status": "not_implemented"})
