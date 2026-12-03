import hashlib
from unittest.mock import patch
import unittest
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory

from scripts.loan_kernel import field_reborrow_matrix as matrix


class FieldMatrixTests(unittest.TestCase):
    def test_frozen_bytes_and_observations_cover_the_original_64_programs(self):
        reference = matrix.load_reference()
        counts = Counter()
        inputs, outcomes = hashlib.sha256(), hashlib.sha256()
        for spec in matrix.variants():
            name = "-".join(spec)
            source = matrix.render(spec)
            digest, observation, extra = reference[name]
            self.assertEqual(hashlib.sha256(source).hexdigest(), digest)
            inputs.update(name.encode() + b"\0" + source + b"\0")
            code, *positions = observation
            ranges = ["-" if pos is None else f"{pos[0]}:{pos[1]}" for pos in positions]
            outcomes.update(("\t".join([name, code, *ranges, str(extra)]) + "\n").encode())
            counts[code] += 1
        self.assertEqual({"ACCEPT": 21, "L0134": 37, "L0135": 6}, counts)
        self.assertEqual("9f1ae3c1bc5d932b6cde73b30da9ae8391e4e49b1d3a8b389e6c75b074eaa7e4", inputs.hexdigest())
        self.assertEqual("dc41024c4fe6bce275e3e079f509788cb0aad01eb28e549a8dea1f0c9231ec76", outcomes.hexdigest())

    def test_reference_header_and_row_width_are_required(self):
        filename = "projected-reborrow-matrix.tsv"
        lines = (matrix.diff.CORPUS / filename).read_text().splitlines()
        for changes in ((0, lines[0] + "\tunused"), (1, lines[1] + "\tbad"),
                        (1, lines[1].rsplit("\t", 1)[0]), (1, lines[1].replace("\t-\t", "\tbad\t", 1))):
            with self.subTest(changes=changes), TemporaryDirectory() as tmp, patch.object(
                    matrix.diff, "CORPUS", Path(tmp)):
                index, changed = changes
                rows = lines.copy()
                rows[index] = changed
                (Path(tmp) / filename).write_text("\n".join(rows) + "\n")
                with self.assertRaises(ValueError):
                    matrix.load_reference()

    def test_compiler_labels_can_reorder_but_a_changed_column_or_error_count_is_visible(self):
        spec = ("inout", "var", "var", "borrow", "inout", "left")
        _, expected, extra = matrix.load_reference()["-".join(spec)]
        with TemporaryDirectory() as directory:
            source = Path(directory) / "main.ko"
            data = matrix.render(spec)
            source.write_bytes(data)

            def location(span):
                def position(offset):
                    before = data[:offset]
                    return {"line": before.count(b"\n") + 1, "column": offset - before.rfind(b"\n")}
                start, end = span
                return {"source": source.name, "byte_start": start, "byte_end": end,
                        "start": position(start), "end": position(end)}

            code, primary, origin, parameter = expected
            labels = [{"kind": "label", "location": location(pos)} for pos in (parameter, origin)]
            error = {"severity": "error", "code": code, "details": labels, "primary": location(primary)}
            native = {"verdict": "REJECT", "diagnostics": [error]}
            self.assertFalse(matrix.compiler_differences(spec, source, native, expected, extra))
            error["primary"]["start"]["column"] += 1
            self.assertIn("primary", matrix.compiler_differences(spec, source, native, expected, extra))
            error["primary"] = location(primary)
            labels[1]["location"] = location(parameter)
            self.assertIn("labels", matrix.compiler_differences(spec, source, native, expected, extra))
            native["diagnostics"].append(error)
            self.assertIn("additional_errors", matrix.compiler_differences(spec, source, native, expected, extra))

    def test_v1_later_diagnostic_contents_are_outside_the_first_error_contract(self):
        errors = [{"code": "L0134"}, {"code": "OTHER"}]
        native = {"verdict": "OUT_OF_SCOPE"}
        self.assertEqual("REJECT", matrix.first_verdict(native, errors))
        self.assertEqual("OUT_OF_SCOPE", matrix.first_verdict(native, errors[::-1]))
        self.assertEqual("OUT_OF_SCOPE", matrix.first_verdict(native, []))

    def test_host_failure_localizes_the_input_and_cannot_be_a_semantic_pass(self):
        reference = matrix.load_reference()
        rows = [expected for _, expected, _ in reference.values()]
        first = next(iter(reference))
        for replacement, exit_code in ((("HOST_ERROR", None, None, None), 2),
                                       (("L0135", (1, 2), (3, 4), (5, 6)), 1)):
            with self.subTest(first=first, replacement=replacement), TemporaryDirectory() as directory, patch.object(
                    matrix.field_matrix_host, "run", return_value=("OK", [replacement] + rows[1:])):
                report, actual_code = matrix.compare(Path(directory), None)
                self.assertEqual(actual_code, exit_code)
                self.assertEqual((report["total"], report["matched"]), (64, 63))
                self.assertEqual([f["case"] for f in report["failures"]], [first])
                self.assertIsNone(report["compiler_sha256"])
                self.assertNotIn("compiler_additional_errors", report)

    def test_disappearing_snapshot_preserves_the_other_63_observations(self):
        reference = matrix.load_reference()
        rows = [expected for _, expected, _ in reference.values()]
        def observe(sources):
            sources[0].unlink()
            return "OK", [("READ_ERROR", None, None, None)] + rows[1:]
        with TemporaryDirectory() as tmp, patch.object(matrix.field_matrix_host, "run", side_effect=observe):
            report, code = matrix.compare(Path(tmp), None)
        self.assertEqual(code, 2)
        self.assertEqual(report["matched"], 63)
        self.assertEqual(report["failures"][0]["case"], next(iter(reference)))
        self.assertIn("source_error", report["failures"][0])

    def test_incomplete_compiler_cannot_inherit_a_successful_rust_batch(self):
        reference = matrix.load_reference()
        rows = [expected for _, expected, _ in reference.values()]
        with TemporaryDirectory() as directory, patch.object(
                matrix.field_matrix_host, "run", return_value=("OK", rows)), patch.object(
                matrix.diff, "v1_check", return_value={"verdict": "TIMEOUT"}) as compiler:
            report, code = matrix.compare(Path(directory), Path(__file__))
            self.assertEqual(code, 2)
            self.assertEqual(report["matched"], 0)
            self.assertEqual(compiler.call_count, 64)
            self.assertTrue(all(row["compiler"]["verdict"] == "TIMEOUT" for row in report["failures"]))
