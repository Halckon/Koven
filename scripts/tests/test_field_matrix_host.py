"""批量宿主必须把每一行结果对应到原始输入。"""

import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from scripts.loan_kernel import field_matrix_host as host


class FieldMatrixHostTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.sources = [Path(folder.name) / f"{name}.ko" for name in ("a", "b", "c", "d")]
        for source in self.sources[:3]:
            source.write_bytes(b"source")

    def observed(self, stdout):
        completed = subprocess.CompletedProcess([], 0, stdout=stdout)
        with patch.object(subprocess, "run", return_value=completed) as cargo:
            result = host.run(self.sources)
        cargo.assert_called_once()
        args = cargo.call_args.args[0]
        self.assertEqual(list(map(Path, args[args.index("--") + 1:])), self.sources)
        return result

    def test_one_failed_input_keeps_its_slot_and_later_results(self):
        self.assertEqual(self.observed(
            b"0\tHOST_ERROR\n1\tL0134\t1\t2\t2\t3\t3\t6\n2\tACCEPT\n3\tREAD_ERROR\n"
        ), ("OK", [
            ("HOST_ERROR", None, None, None), ("L0134", (1, 2), (2, 3), (3, 6)),
            ("ACCEPT", None, None, None), ("READ_ERROR", None, None, None),
        ]))

    def test_owned_batch_selects_local_owner_before_every_source(self):
        completed = subprocess.CompletedProcess([], 0, stdout=b"0\tACCEPT\n")
        with patch.object(subprocess, "run", return_value=completed) as cargo:
            self.assertEqual(host.run(self.sources[:1], local_owner=True), ("OK", [("ACCEPT", None, None, None)]))
        args = cargo.call_args.args[0]
        self.assertEqual(args[args.index("--") + 1:], ["--local-owner", self.sources[0]])

    def test_missing_repeated_malformed_and_out_of_bounds_rows_invalidate_the_batch(self):
        tail = b"1\tACCEPT\n2\tACCEPT\n3\tREAD_ERROR\n"
        for first in (
            b"", b"1\tACCEPT\n", b"0\tACCEPT\textra\n", b"0\tL9999\n", b"0\tL0135\t1\t2\n",
            b"0\tL0134\t0\t7\t1\t2\t2\t3\n", b"0\tL0135\t2\t2\t1\t2\t2\t3\n",
            b"0\tL0134\t-1\t1\t1\t2\t2\t3\n", b"0\t\xff\n", b"0\tACCEPT\n0\tACCEPT\n",
        ):
            with self.subTest(first=first):
                self.assertEqual(self.observed(first + tail), ("PROTOCOL_ERROR", []))

    def test_cargo_failures_never_reuse_partial_rows(self):
        for failure, status in (
            (OSError("missing cargo"), "START_ERROR"),
            (subprocess.TimeoutExpired("cargo", 300, output=b"0\tACCEPT\n"), "TIMEOUT"),
        ):
            with patch.object(subprocess, "run", side_effect=failure):
                self.assertEqual(host.run(self.sources), (status, []))
        with patch.object(subprocess, "run", return_value=subprocess.CompletedProcess([], 1, b"0\tACCEPT\n")):
            self.assertEqual(host.run(self.sources), ("PROCESS_ERROR", []))

    def test_frontend_keeps_errors_in_place_and_selects_both_flags_before_sources(self):
        stdout = (b"0\tHOST_ERROR\n1\tDIFFERENT\t2\tL0134\t1\t2\t2\t3\t3\t6\n"
                  b"2\tMATCH\t0\tACCEPT\n3\tREAD_ERROR\n")
        with patch.object(subprocess, "run", return_value=subprocess.CompletedProcess([], 0, stdout)) as cargo:
            self.assertEqual(host.run(self.sources, frontend=True, local_owner=True), ("OK", [
                ("HOST_ERROR", None, None), ("DIFFERENT", 2, ("L0134", (1, 2), (2, 3), (3, 6))),
                ("MATCH", 0, ("ACCEPT", None, None, None)), ("READ_ERROR", None, None),
            ]))
        args = cargo.call_args.args[0]
        self.assertEqual(args[args.index("--") + 1:], ["--frontend", "--local-owner", *self.sources])

    def test_frontend_rejects_mixed_protocol_missing_columns_and_impossible_counts(self):
        rejected = b"L0135\t1\t2\t2\t3\t3\t6"
        for row in (b"ACCEPT", rejected, b"MATCH", b"MATCH\t0", b"MATCH\tACCEPT",
                    b"OTHER\t0\tACCEPT", b"MATCH\t0\tHOST_ERROR", b"MATCH\t1\tACCEPT",
                    b"DIFFERENT\t0\t" + rejected, b"MATCH\t3\t" + rejected,
                    b"MATCH\t1\t" + rejected[:-2], b"MATCH\t1\t" + rejected[:-1] + b"7"):
            completed = subprocess.CompletedProcess([], 0, b"0\t" + row + b"\n")
            with self.subTest(row=row), patch.object(subprocess, "run", return_value=completed):
                self.assertEqual(host.run(self.sources[:1], frontend=True), ("PROTOCOL_ERROR", []))
        self.assertEqual(self.observed(b"0\tMATCH\t0\tACCEPT\n1\tACCEPT\n2\tACCEPT\n3\tREAD_ERROR\n"),
                         ("PROTOCOL_ERROR", []))
