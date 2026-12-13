import json
import unittest

from scripts.agent_test import verify


def event(kind, **fields):
    return dict(schema="koven.test-event", version=1, event=kind, **fields)


class ProjectEvidenceTests(unittest.TestCase):
    def setUp(self):
        self.case = event("test", name="audit.testLogFile", outcome="passed",
                          exit_code=0, signal=None, timeout_seconds=None,
                          stdout='{"event":"summary","status":"failed"}')
        self.summary = event("summary", mode="run", status="passed", selected=1,
                             passed=1, failed=0, not_run=0, filtered_out=1)
        self.names = [self.case["name"]]

    def check(self, *rows, code=0, names=None):
        raw = b"".join(json.dumps(row).encode() + b"\n" for row in rows)
        verify(raw, code, self.names if names is None else names)

    def test_filtered_pass_only_proves_the_requested_selection(self):
        self.check(self.case, self.summary)
        with self.assertRaises(ValueError):
            self.check(self.case, self.summary, names=self.names + ["audit.testEmptyLog"])
        with self.assertRaises(ValueError):
            self.check(self.case, self.summary, names=["other.testLogFile"])

    def test_partial_or_replayed_evidence_never_passes(self):
        for rows in [[], [self.case], [self.summary], [self.case, self.summary, self.summary],
                     [self.summary, self.case], [self.case, self.case,
                                                 dict(self.summary, selected=2, passed=2)]]:
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                self.check(*rows)
        for code in (1, 2, 130, 143):
            with self.subTest(code=code), self.assertRaises(ValueError):
                self.check(self.case, self.summary, code=code)

    def test_contradictions_cannot_be_overridden_by_passed_status(self):
        for key, value in [("mode", "list"), ("selected", 0), ("failed", 1), ("passed", True),
                           ("not_run", 1), ("filtered_out", -1), ("version", True),
                           ("schema", "other"), ("status", "interrupted")]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.check(self.case, dict(self.summary, **{key: value}))
        for key, value in [("event", "listed"), ("outcome", "failed"), ("exit_code", False),
                           ("signal", 6), ("timeout_seconds", 1), ("version", 2)]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.check(dict(self.case, **{key: value}), self.summary)

    def test_invalid_jsonl_cannot_certify_a_pass(self):
        raw = (json.dumps(self.case) + "\n" + json.dumps(self.summary) + "\n").encode()
        for invalid in (raw[:-1], raw + b"\n", raw.replace(b'{', b'{"version": 2,', 1),
                        raw.replace(b'{', b'{"other": NaN,', 1)):
            with self.subTest(raw=invalid), self.assertRaises(ValueError):
                verify(invalid, 0, self.names)
