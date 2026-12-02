"""#518 的主诊断仍匹配时，附加证据必须能识别独立的来源错误。"""

import hashlib
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from scripts.loan_kernel import ir1_move_witness_replay as replay
from scripts.loan_kernel import kernel_differential as baseline


def location(source, line):
    column, lo, hi = baseline.source_span(source, line, b"original")
    return {"source": source.name, "start": {"line": line, "column": column},
            "end": {"line": line, "column": column + 8}, "byte_start": lo, "byte_end": hi}


class MoveWitnessReplay(unittest.TestCase):
    def setUp(self):
        self.name = "use-after-move"
        self.source = baseline.CORPUS / (self.name + ".ko")
        self.label = {"kind": "label", "message": "value was moved here",
                      "location": location(self.source, 5)}

    def compare(self, details):
        diagnostic = {"code": "L0131", "severity": "error", "primary": location(self.source, 6),
                      "details": details}
        with patch.object(baseline, "v1_check", return_value={"verdict": "REJECT", "diagnostics": [diagnostic]}):
            return replay.compare(self.name, None)

    def test_prior_label_is_required_even_when_the_primary_still_matches(self):
        self.assertEqual(self.compare([self.label])["status"], "matched")
        moved = self.label["location"]
        for labels in ([], [self.label, self.label],
                       [dict(self.label, message="different reason")],
                       [dict(self.label, location=dict(moved, source="other.ko"))],
                       [dict(self.label, location=location(self.source, 6))]):
            with self.subTest(labels=labels):
                result = self.compare(labels)
                self.assertEqual(result["baseline_status"], "matched")
                self.assertFalse(result["prior_move_matched"])
                self.assertEqual(result["status"], "mismatch")

    def test_wrong_reference_subject_cannot_be_hidden_by_the_correct_rule_and_line(self):
        reference = baseline.prototype_check(baseline.CORPUS / (self.name + ".lk"))
        reference["diagnostics"][0]["message"] = "other 已被移动或可能已被移动"
        with patch.object(baseline, "prototype_check", return_value=reference):
            result = self.compare([self.label])
        self.assertEqual(result["baseline_status"], "matched")
        self.assertTrue(result["prior_move_matched"])
        self.assertFalse(result["subject_matched"])
        self.assertEqual(result["status"], "mismatch")

    def test_ambiguous_graph_or_unrecognized_reference_message_remains_uncompared(self):
        with patch.object(replay, "unique_prior_move", return_value=None):
            ambiguous = self.compare([self.label])
        self.assertEqual(ambiguous["status"], "not_compared")
        self.assertIsNone(ambiguous["prior_move_matched"])
        reference = baseline.prototype_check(baseline.CORPUS / (self.name + ".lk"))
        reference["diagnostics"][0]["message"] = "K8"
        with patch.object(baseline, "prototype_check", return_value=reference):
            unknown = self.compare([self.label])
        self.assertEqual(unknown["status"], "not_compared")
        self.assertIsNone(unknown["subject_matched"])

    def test_graph_origin_must_select_the_independent_prior_statement(self):
        from scripts.loan_kernel.ir0_graph import Span

        with patch.object(replay, "unique_prior_move", return_value=Span(124, 137)):
            result = self.compare([self.label])
        self.assertEqual(result["baseline_status"], "matched")
        self.assertTrue(result["subject_matched"])
        self.assertEqual(result["status"], "mismatch")

    def fixture_pair(self, root):
        koven = root / self.source.name
        model = koven.with_suffix(".lk")
        koven.write_bytes(self.source.read_bytes())
        model.write_bytes(self.source.with_suffix(".lk").read_bytes())
        return koven, model

    def test_crlf_graph_origin_indexes_the_original_lk_bytes(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            _, model = self.fixture_pair(root)
            raw = model.read_bytes().replace(b"\n", b"\r\n")
            model.write_bytes(raw)
            with patch.object(baseline, "CORPUS", root):
                result = self.compare([self.label])
        start = raw.index(b"move original")
        self.assertEqual("matched", result["status"])
        self.assertEqual({"start": start, "end": start + len(b"move original")}, result["graph_prior"])
        self.assertEqual(hashlib.sha256(raw).hexdigest(), result["lk_sha256"])

    def test_unique_selected_function_can_be_renamed(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            for path in self.fixture_pair(root):
                path.write_bytes(path.read_bytes().replace(b"fun transfer(", b"fun relocate("))
            with patch.object(baseline, "CORPUS", root):
                result = self.compare([self.label])
        self.assertTrue(result["subject_matched"])
        self.assertTrue(result["prior_move_matched"])
        self.assertEqual("matched", result["status"])

    def test_compiler_mutation_is_uncompared_and_preserves_original_inputs_and_hashes(self):
        diagnostic = {"code": "L0131", "severity": "error", "primary": location(self.source, 6),
                      "details": [self.label]}
        for operation in ("append", "delete"):
            with self.subTest(operation=operation), TemporaryDirectory() as directory:
                root = Path(directory)
                koven, model = self.fixture_pair(root)
                original_ko, original_lk = koven.read_bytes(), model.read_bytes()

                def mutating_check(compiler, path):
                    if operation == "append":
                        with path.open("ab") as stream:
                            stream.write(b"\n")
                    else:
                        path.unlink()
                    return {"verdict": "REJECT", "diagnostics": [diagnostic]}

                with (patch.object(baseline, "CORPUS", root),
                      patch.object(baseline, "v1_check", side_effect=mutating_check) as check):
                    result = replay.compare(self.name, None)
                check.assert_called_once()
                self.assertNotEqual(koven.resolve(), check.call_args.args[1].resolve())
                self.assertEqual("not_compared", result["status"])
                self.assertIsNone(result["prior_move_matched"])
                self.assertEqual(hashlib.sha256(original_ko).hexdigest(), result["ko_sha256"])
                self.assertEqual(hashlib.sha256(original_lk).hexdigest(), result["lk_sha256"])
                self.assertEqual(original_ko, koven.read_bytes())
                self.assertEqual(original_lk, model.read_bytes())
