"""整值移动差分协议的边界，不依赖宿主安装 Rust 编译器。"""

import contextlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from scripts.loan_kernel import checker, kernel_differential as differential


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
