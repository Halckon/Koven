"""Check the benchmark against test-event v1 independently of native builds."""

from contextlib import redirect_stderr, redirect_stdout
from hashlib import sha256
from io import StringIO
import json
from pathlib import Path
from subprocess import CompletedProcess
import tempfile
import unittest
from unittest.mock import patch

from bench import kovenc_test_bench as bench


def events(size, mode):
    listing = mode == "list"
    selected = 1 if mode == "filter" else size
    common = {"schema": "koven.test-event", "version": 1}
    rows = []
    for n in range(1, selected + 1):
        row = dict(common, event="listed" if listing else "test", name=f"sample.testCase{n:03}",
                   location={"path": "tests/sample/cases.ko", "line": n + 2, "column": 5})
        if not listing:
            row.update(outcome="passed", duration_ms=3, exit_code=0, signal=None,
                       timeout_seconds=None, stdout="", stderr="",
                       stdout_truncated=False, stderr_truncated=False)
        rows.append(row)
    rows.append(dict(common, event="summary", mode="list" if listing else "run",
                     status="listed" if listing else "passed", selected=selected,
                     filtered_out=size - selected, passed=0 if listing else selected,
                     failed=0, not_run=selected if listing else 0))
    return rows


def encode(rows):
    return b"".join(json.dumps(row).encode() + b"\n" for row in rows)


class TestBenchmark(unittest.TestCase):
    @patch("sys.argv", ["bench", "--compiler", __file__, "--size", "10", "--rounds", "2"])
    @patch("bench.kovenc_test_bench.subprocess.run")
    def test_only_publish_complete_rounds(self, run):
        def invoke(command, capture_output):
            self.assertTrue(capture_output)
            self.assertEqual(command[1:4], ["--message-format=json", "test", "--project"])
            self.assertTrue(command[4].is_file())
            mode = {("--list",): "list", ("--filter", "sample.testCase001"): "filter",
                    (): "full"}[tuple(command[5:])]
            return CompletedProcess(command, 0, encode(events(10, mode)), b"")

        run.side_effect = invoke
        with redirect_stdout(StringIO()) as output:
            bench.main()
        report = json.loads(output.getvalue())
        self.assertEqual(run.call_count, 6)
        self.assertEqual(report["compiler_sha256"], sha256(Path(__file__).read_bytes()).hexdigest())
        self.assertEqual(report["rounds"], 2)
        project, = report["projects"]
        self.assertEqual(project["size"], 10)
        self.assertEqual(len(project["wall_ns"]), 2)
        for times in project["wall_ns"]:
            self.assertEqual(set(times), {"list", "filter", "full"})

        run.side_effect = [CompletedProcess([], 0, encode(events(10, "list")), b""),
                           CompletedProcess([], 0, b"{}", b"")]
        with redirect_stdout(StringIO()) as output, redirect_stderr(StringIO()) as errors:
            with self.assertRaises(SystemExit) as failure:
                bench.main()
        self.assertNotEqual(failure.exception.code, 0)
        self.assertEqual(output.getvalue(), "")
        self.assertIn("mode=filter", errors.getvalue())

    def test_unique_filter_and_all_sizes(self):
        self.assertEqual(bench.SIZES, (1, 10, 50, 100))
        for size in bench.SIZES:
            with tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                hashes = bench.project(root, size)
                self.assertEqual(set(hashes), {"project.toml", "src/sample/model.ko",
                                               "tests/sample/cases.ko"})
                source = (root / "tests/sample/cases.ko").read_text()
                self.assertEqual(source.count("fun testCase"), size)
                self.assertEqual(source.count("fun testCase001"), 1)
            for mode in ("list", "filter", "full"):
                bench.validate(encode(events(size, mode)), size, mode)

    def test_reject_false_success(self):
        rows = events(10, "filter")
        for index, changes in [
            (0, {"name": "sample.testCase010"}), (0, {"location": {}}),
            (0, {"version": True}), (0, {"duration_ms": -1}),
            (0, {"outcome": "aborted"}), (0, {"exit_code": False}),
            (1, {"filtered_out": 0}), (1, {"failed": 1}), (1, {"status": "error"}),
        ]:
            bad = rows.copy()
            bad[index] = dict(rows[index], **changes)
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                bench.validate(encode(bad), 10, "filter")
        for bad in [b"invalid", encode(rows[:-1]), encode(rows[::-1]), encode(rows * 2)]:
            with self.assertRaises(ValueError):
                bench.validate(bad, 10, "filter")

    @patch("bench.kovenc_test_bench.subprocess.run")
    def test_bad_command_cannot_return_a_time(self, run):
        good = encode(events(1, "full"))
        for code, out, err in [(1, good, b""), (0, good, b"error"), (0, b"", b"")]:
            run.return_value = CompletedProcess([], code, out, err)
            with self.assertRaises(ValueError):
                bench.measure(Path("kovenc"), Path("project.toml"), 1, "full")


if __name__ == "__main__":
    unittest.main()
