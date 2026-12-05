import contextlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from scripts.loan_kernel import caller_rust_replay as replay


class CallerRustTransportTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.path = Path(self.tmp.name) / "caller-arm-local.ko"
        self.path.write_bytes("甲乙".encode())
        self.accept = {"kind": "borrow", "local": 0, "verdict": "ACCEPT", "field": 0, "end": 6}
        self.reject = {"kind": "owner", "local": 0, "verdict": "REJECT", "code": "L0131",
                       "primary": [3, 6], "origin": [0, 3], "parameter": [0, 3]}
        self.good = {"index": 0, "status": "OK", "then": [self.accept], "else": [self.reject]}

    def invoke(self, data=b"", paths=None, code=0, error=None):
        with patch.object(replay.subprocess, "run", side_effect=error,
                          return_value=subprocess.CompletedProcess([], code, data, b"")) as run:
            with contextlib.redirect_stderr(io.StringIO()):
                actual = replay.run(paths if paths is not None else [self.path])
        return actual, run

    def test_preserves_source_failures_and_uses_one_locked_offline_invocation(self):
        missing = self.path.with_name("missing.ko")
        rows = [self.good, {"index": 1, "status": "READ_ERROR"}, {"index": 2, "status": "HOST_ERROR"}]
        paths = [self.path, missing, self.path]
        actual, invoked = self.invoke(("\n".join(map(json.dumps, rows)) + "\n").encode(), paths)
        self.assertEqual(actual, ("OK", rows))
        invoked.assert_called_once_with(
            ["cargo", "run", "--quiet", "--locked", "--offline", "--manifest-path", str(replay.MANIFEST),
             "--example", "caller_branches", "--", *map(str, paths)], capture_output=True, timeout=600)

    def test_process_failures_are_distinct_from_a_malformed_success(self):
        for reason, expected in ((FileNotFoundError(), "TOOL_ERROR"),
                                 (subprocess.TimeoutExpired("cargo", 600), "TIMEOUT")):
            with self.subTest(reason=reason):
                self.assertEqual(self.invoke(error=reason)[0], (expected, []))
        self.assertEqual(self.invoke(b"\xff", code=2)[0], ("TOOL_ERROR", []))

    def test_bad_line_never_leaks_a_partial_batch(self):
        first = json.dumps(self.good).encode() + b"\n"
        for suffix in (b"", b"\xff", b"garbage", b"[]", b'{"index":true,"status":"READ_ERROR"}',
                       b'{"index":1,"index":1,"status":"READ_ERROR"}', b'{"index":0,"status":"HOST_ERROR"}',
                       b'{"index":1,"status":"PASS"}', b'{"index":1,"status":"READ_ERROR","then":[]}',
                       b'{"index":1,"status":"READ_ERROR"}\n\n'):
            with self.subTest(suffix=suffix):
                self.assertEqual(self.invoke(first + suffix, [self.path, self.path])[0],
                                 ("PROTOCOL_ERROR", []))

    def test_invalid_arm_or_operand_is_a_protocol_failure(self):
        for arm in ([], {}, [self.reject], [self.accept, self.accept], [self.reject, self.accept],
                    [dict(self.reject, local=1)], [dict(self.accept, end=7)],
                    [dict(self.accept, end=0)], [dict(self.accept, local=True)],
                    [dict(self.accept, field=-1)], [dict(self.accept, end=1.0)],
                    [dict(self.accept, extra=1)], [dict(self.reject, origin=[3, 3])],
                    [dict(self.reject, parameter=[-1, 1])], [dict(self.reject, primary=[2, 7])],
                    [dict(self.reject, primary=[False, 3])], [dict(self.reject, code="unknown")],
                    [dict(self.reject, verdict="ACCEPT")], [None]):
            with self.subTest(arm=arm):
                self.assertEqual(self.invoke(json.dumps(dict(self.good, then=arm)).encode())[0],
                                 ("PROTOCOL_ERROR", []))
