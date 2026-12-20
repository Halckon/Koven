"""E02 的差分必须识别仍在运行内建实现、错误的拒绝原因以及错误的副作用顺序。"""

import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from scripts.loan_kernel import stdlib_get_or_null as probe


class GetOrNullTests(unittest.TestCase):
    def test_accepted_move_only_read_is_not_a_valid_rejection(self):
        with TemporaryDirectory() as tmp, patch("subprocess.run") as run:
            source = Path(tmp) / "main.ko"
            source.write_text('fun main(): Unit { val hit = listOf("x").getOrNull(0) }')
            run.return_value = subprocess.CompletedProcess([], 0, b"", b"")
            with self.assertRaises(ValueError):
                probe.reject("candidate", source, "L0136", 'listOf("x").getOrNull(0)')

    def test_matching_code_at_another_call_must_fail(self):
        with TemporaryDirectory() as tmp, patch("subprocess.run") as run:
            source = Path(tmp) / "main.ko"
            source.write_text("xs.getOrNull(1)\nxs.getOrNull(0)")
            primary = {"source": "main.ko", "byte_start": 0, "byte_end": 15}
            diagnostic = {"schema": "koven.diagnostic", "version": 1, "code": "L0136",
                          "severity": "error", "primary": primary}
            run.return_value = subprocess.CompletedProcess([], 1, b"", json.dumps(diagnostic).encode())
            with self.assertRaises(ValueError):
                probe.reject("candidate", source, "L0136", "xs.getOrNull(0)")

    def test_wrong_order_duplicate_or_missing_drop_and_native_failure_are_not_matches(self):
        expected = b"receiver\nindex 1\n11\ndrop\n"
        with TemporaryDirectory() as tmp, patch("subprocess.run") as run:
            source = Path(tmp) / "main.ko"
            source.write_text("fun main(): Unit {}")
            for status, output, error in (
                (0, b"index 1\nreceiver\n11\ndrop\n", b""),
                (0, b"receiver\nindex 1\nindex 1\n11\ndrop\n", b""),
                (0, expected[:-5], b""), (2, expected, b""), (0, expected, b"error"),
            ):
                with self.subTest(status=status, output=output, error=error):
                    run.side_effect = [subprocess.CompletedProcess([], 0, b"", b""),
                                       subprocess.CompletedProcess([], status, output, error)]
                    with self.assertRaises(ValueError):
                        probe.native("candidate", source, expected)

    def test_an_unrelated_build_failure_is_not_the_known_nullable_boundary(self):
        with TemporaryDirectory() as tmp, patch("subprocess.run") as run:
            source = Path(tmp) / "main.ko"
            source.write_text("fun main(): Unit {}")
            run.side_effect = [subprocess.CompletedProcess([], 0, b"", b""),
                               subprocess.CompletedProcess([], 2, b"", b"linker not found")]
            with self.assertRaises(ValueError):
                probe.native("candidate", source, b"0 11 0\n", allow_unsupported=True)

    def test_an_improved_control_is_reported_but_required_coverage_cannot_regress(self):
        expected = b"0 11 0\n"
        with TemporaryDirectory() as tmp, patch("subprocess.run") as run:
            source = Path(tmp) / "main.ko"
            source.write_text("fun main(): Unit {}")
            check = subprocess.CompletedProcess([], 0, b"", b"")
            unsupported = subprocess.CompletedProcess([], *probe.UNSUPPORTED)
            run.side_effect = [check, unsupported, check, subprocess.CompletedProcess([], 0, expected, b""),
                               check, unsupported]
            self.assertEqual("UnsupportedNode", probe.native("candidate", source, expected, allow_unsupported=True))
            self.assertEqual("matched", probe.native("candidate", source, expected, allow_unsupported=True))
            with self.assertRaises(ValueError):
                probe.native("candidate", source, expected)

    def test_skipping_the_mutated_helpers_cannot_count_as_equivalence(self):
        with TemporaryDirectory() as tmp, patch("subprocess.run") as run:
            source = Path(tmp) / "dispatch.ko"
            source.write_bytes((probe.SNIPPETS / "dispatch.ko.in").read_bytes())
            run.side_effect = [subprocess.CompletedProcess([], 0, b"", b""),
                               subprocess.CompletedProcess([], 0, b"7 11 13 17 19\n", b"")]
            with self.assertRaises(ValueError):
                probe.native("candidate", source, b"0 0 0 17 19\n")

    def test_identical_primary_must_not_hide_an_extra_private_declaration_label(self):
        source = Path("moved-receiver-List.ko")
        baseline = {"code": "L0131", "primary": {"byte_start": 67, "byte_end": 69},
                    "details": [{"message": "value was moved here"}]}
        private = {"message": "selected parameter declared here",
                   "location": {"source": "koven-std/koven/algorithms/transforms.ko"}}
        candidate = dict(baseline, details=baseline["details"] + [private])
        with patch.object(probe, "cases", return_value=[]), patch.object(
            probe, "rejections", return_value=[(source, "L0131", "xs")]
        ), patch.object(probe, "reject", side_effect=[baseline, candidate]):
            with self.assertRaisesRegex(ValueError, "diagnostic changed"):
                probe.compare("builtin", "candidate", Path("."))
