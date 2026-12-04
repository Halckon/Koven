import hashlib
import io
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from scripts.loan_kernel import owned_field_native as native


ACCEPT = ("ACCEPT", None, None, None)


class OwnedFieldNativeTests(unittest.TestCase):
    def test_ordered_source_bytes_and_observations_match_the_two_original_batches(self):
        batches = (
            (False, "6c0dc63f91ce58fe78c0462f0a6f9b88e1296337f1167e96b10dd1da5fff8a59"),
            (True, "313a6786b73a96c19673209d2a976b94864d4fde52b257173928adf784c29200"),
        )
        for observe_drop, expected_digest in batches:
            cases = list(native.controls(observe_drop))
            with self.subTest(observe_drop=observe_drop):
                self.assertEqual(8, len(cases))
                digest = hashlib.sha256()
                for name, source, output in cases:
                    digest.update(name.encode() + b"\0" + source + b"\0")
                    if name.endswith("-left"):
                        call, drop = b"left\nright\nwritten\nleft\n", b"drop\nleft\nwritten\n"
                    else:
                        call, drop = b"right\nleft\nwritten\nright\n", b"drop\nwritten\nright\n"
                    self.assertEqual(call + (drop if observe_drop else b""), output, name)
                self.assertEqual(expected_digest, digest.hexdigest())

    def test_host_check_and_run_each_read_all_sixteen_distinct_sources(self):
        compiler = Path(sys.executable).resolve()
        with TemporaryDirectory() as tmp:
            directory = Path(tmp)
            cases = {
                directory / batch / name / "main.ko": (source, expected)
                for batch in ("plain", "deinit")
                for name, source, expected in native.controls(batch == "deinit")
            }
            observed = {"host": [], "check": [], "run": []}

            def host(paths, *, local_owner):
                self.assertTrue(local_owner)
                observed["host"].extend((p, p.read_bytes()) for p in paths)
                return "OK", [ACCEPT] * len(paths)

            def check(binary, source):
                self.assertEqual(compiler, binary)
                observed["check"].append((source, source.read_bytes()))
                return {"verdict": "ACCEPT", "diagnostics": []}

            def run(argv, *, cwd, capture_output, timeout):
                self.assertEqual([str(compiler), "run", "main.ko"], argv)
                self.assertTrue(capture_output)
                self.assertEqual(60, timeout)
                path = cwd / argv[-1]
                observed["run"].append((path, path.read_bytes()))
                return subprocess.CompletedProcess(argv, 0, cases[path][1], b"")

            with patch.object(native.field_matrix_host, "run", host), patch.object(
                    native.diff, "v1_check", check), patch.object(native.subprocess, "run", run):
                self.assertEqual(16, native.compare(compiler, directory))
            expected = [(p, source) for p, (source, _) in cases.items()]
            for stage, observations in observed.items():
                self.assertEqual(expected, observations, stage)

    def test_incomplete_host_static_rejection_and_native_failures_propagate(self):
        first_stdout = b"left\nright\nwritten\nleft\n"
        scenarios = (
            ("short host batch", "OK", [], "ACCEPT", None),
            ("host rejected", "OK", [("L0135", None, None, None)], "ACCEPT", None),
            ("host failed", "PROCESS_ERROR", None, "ACCEPT", None),
            ("static rejected", "OK", None, "REJECT", None),
            ("native status", "OK", None, "ACCEPT", (1, first_stdout, b"")),
            ("native stdout", "OK", None, "ACCEPT", (0, first_stdout.rstrip(), b"")),
            ("native stderr", "OK", None, "ACCEPT", (0, first_stdout, b"unexpected")),
            ("native timeout", "OK", None, "ACCEPT", subprocess.TimeoutExpired("kovenc", 60)),
        )
        for label, status, rows, verdict, result in scenarios:
            def host(paths, *, local_owner):
                if rows:
                    return status, rows + [ACCEPT] * (len(paths) - len(rows))
                return status, [ACCEPT] * len(paths) if rows is None else rows

            def run(argv, **kwargs):
                self.assertEqual("val-positional-left", kwargs["cwd"].name)
                if isinstance(result, subprocess.TimeoutExpired):
                    raise result
                self.assertIsNotNone(result, label)
                return subprocess.CompletedProcess(argv, *result)

            with self.subTest(label=label), TemporaryDirectory() as tmp, patch.object(
                    native.field_matrix_host, "run", host), patch.object(
                    native.diff, "v1_check", return_value={"verdict": verdict, "diagnostics": []}), patch.object(
                    native.subprocess, "run", run), self.assertRaises((ValueError, subprocess.TimeoutExpired)):
                native.compare(Path(sys.executable), Path(tmp))

    def test_retargeted_link_never_changes_the_reported_compiler_identity(self):
        with TemporaryDirectory() as tmp:
            directory = Path(tmp)
            first, second, link = (directory / name for name in ("first", "second", "kovenc"))
            first.write_bytes(b"first compiler")
            second.write_bytes(b"second compiler")
            link.symlink_to(first)

            def retarget(compiler, _):
                self.assertEqual(first.resolve(), compiler)
                link.unlink()
                link.symlink_to(second)
                return 16

            output = io.StringIO()
            with patch.object(native, "compare", retarget), patch("sys.stdout", output):
                native.main(["--compiler", str(link)])
            self.assertIn(native.diff.sha256(first), output.getvalue())
            self.assertNotIn(native.diff.sha256(second), output.getvalue())

            def replace_compiler(compiler, _):
                compiler.write_bytes(b"changed during replay")
                return 16

            with patch.object(native, "compare", replace_compiler), patch("sys.stderr", new_callable=io.StringIO) as err:
                with self.assertRaises(SystemExit) as failed:
                    native.main(["--compiler", str(link)])
                self.assertEqual(1, failed.exception.code)
                self.assertIn("compiler changed", err.getvalue())
