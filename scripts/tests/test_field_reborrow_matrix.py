import hashlib
import io
from unittest.mock import patch
import unittest
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory

from scripts.loan_kernel import field_reborrow_matrix as matrix


class FieldMatrixTests(unittest.TestCase):
    def test_owned_batch_replays_original_sources_and_each_compiler_error_count(self):
        # 来自 #562 原生成器及 4b907093 编译器的逐例首码和额外错误数。
        inputs, results = hashlib.sha256(), hashlib.sha256()
        counts = Counter()
        with TemporaryDirectory() as directory:
            for spec, spelling, source, digest, expected, extra in matrix.prepare_cases(
                    Path(directory), False, owned=True):
                name = "-".join((*spec, spelling))
                self.assertEqual(source.relative_to(directory), Path(name, "main.ko"))
                data = source.read_bytes()
                self.assertEqual(hashlib.sha256(data).hexdigest(), digest)
                inputs.update(name.encode() + b"\0" + data + b"\0")
                results.update(f"{name}\t{expected[0]}\t{extra}\n".encode())
                counts[expected[0]] += 1
                if name == "val-var-var-borrow-inout-left-reverse":
                    self.assertEqual(expected, ("L0135", (189, 195), (173, 174), (60, 79)))
                if name == "var-var-val-inout-inout-right-reverse":
                    self.assertEqual(expected, ("L0134", (172, 173), (135, 136), (80, 100)))
        self.assertEqual(counts, {"ACCEPT": 52, "L0134": 52, "L0135": 24})
        self.assertEqual(inputs.hexdigest(), "b1aacfa99f504ccf3af3876bc88a18eb86a35cfc5ed767bbf37abc33a9600f15")
        self.assertEqual(results.hexdigest(), "e6b9eec32cbbf224be4c31013b7a2ab9ad2162142b6f43e8e3f5fe2ababd14e1")

    def test_owned_batch_requires_a_distinct_host_entry(self):
        with TemporaryDirectory() as tmp, patch.object(
                matrix.field_matrix_host, "run", return_value=("PROCESS_ERROR", [])) as host:
            report, exit_code = matrix.compare(Path(tmp), None, owned=True)
            self.assertEqual((report["total"], exit_code), (128, 2))
            self.assertEqual(host.call_args.kwargs, {"local_owner": True})
        with patch("sys.stderr", new_callable=io.StringIO), self.assertRaises(SystemExit) as error:
            matrix.main(["--rust-only", "--owned", "--named"])
        self.assertEqual(error.exception.code, 2)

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

    def test_named_batch_locks_source_identity_order_and_per_spelling_outcomes(self):
        inputs = hashlib.sha256()
        counts, extras = Counter(), Counter()
        with TemporaryDirectory() as directory:
            for spec, spelling, source, digest, expected, extra in matrix.prepare_cases(Path(directory), True):
                name = "-".join((spelling, *spec))
                self.assertEqual(source.relative_to(directory), Path(name, "main.ko"))
                data = source.read_bytes()
                self.assertEqual(hashlib.sha256(data).hexdigest(), digest)
                inputs.update(name.encode() + b"\0" + data + b"\0")
                counts[spelling, expected[0]] += 1
                extras[spelling] += extra
        per_spelling = {"ACCEPT": 21, "L0134": 37, "L0135": 6}
        spellings = ("named", "mixed", "reverse")
        self.assertEqual(counts, {(s, code): n for s in spellings for code, n in per_spelling.items()})
        self.assertEqual(extras, {s: 11 for s in spellings})
        self.assertEqual(inputs.hexdigest(), "be66a5ff0902ac79d66d25887e409e6afa700f758c15809ab7d3c37531d06c14")

    def test_reverse_calls_use_source_order_and_the_selected_declaration(self):
        # 同字段后读的 origin 指向前一实参的 &，parameter 指向声明在前的 seen。
        # 不同字段先写 val，或只读父下连续写时，首错都指向实参在前的 target。
        expected_rows = {
            "reverse-inout-var-var-borrow-inout-left": (("L0135", (185, 194), (166, 167), (60, 79)), 0),
            "reverse-inout-var-val-inout-inout-right": (("L0134", (165, 166), (128, 132), (80, 100)), 0),
            "reverse-borrow-var-var-inout-inout-right": (("L0134", (166, 167), (129, 133), (80, 100)), 1),
        }
        with TemporaryDirectory() as directory:
            actual = {path.parent.name: (expected, extra)
                      for _, _, path, _, expected, extra in matrix.prepare_cases(Path(directory), True)
                      if path.parent.name in expected_rows}
        self.assertEqual(actual, expected_rows)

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

    def test_named_comparison_localizes_a_reverse_span_mismatch_or_incomplete_replay(self):
        name = "reverse-inout-var-var-borrow-inout-left"
        with TemporaryDirectory() as directory:
            expected = {path.parent.name: observation for _, _, path, _, observation, _
                        in matrix.prepare_cases(Path(directory), True)}
        for replacement, exit_code in (
                (("L0135", (185, 194), (166, 167), (81, 101)), 1),
                (("HOST_ERROR", None, None, None), 2)):
            def observe(sources):
                return "OK", [replacement if p.parent.name == name else expected[p.parent.name] for p in sources]
            with self.subTest(replacement=replacement), TemporaryDirectory() as tmp, patch.object(
                    matrix.field_matrix_host, "run", side_effect=observe):
                report, actual_code = matrix.compare(Path(tmp), None, named=True)
                self.assertEqual(actual_code, exit_code)
                self.assertEqual((report["total"], report["matched"]), (192, 191))
                self.assertEqual([f["case"] for f in report["failures"]], [name])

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
