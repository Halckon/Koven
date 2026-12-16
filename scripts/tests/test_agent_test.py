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

    def report(self, *rows, code, names=None):
        from scripts.agent_test import assess
        raw = b"".join(json.dumps(row).encode() + b"\n" for row in rows)
        return assess(raw, code, names or self.names)

    def test_crash_is_distinct_from_timeout_and_program_output_is_not_evidence(self):
        summary = dict(self.summary, status="failed", failed=1, passed=0)
        for outcome, sig, limit in (("crashed", 11, None), ("timeout", 9, 5), ("aborted", 6, None)):
            case = dict(self.case, outcome=outcome, exit_code=None, signal=sig, timeout_seconds=limit)
            report = self.report(case, summary, code=1)
            self.assertEqual(report["status"], "failed")
            self.assertEqual(report["failures"], [dict(name=self.names[0], outcome=outcome,
                                                      exit_code=None, signal=sig, timeout_seconds=limit)])
            self.assertNotIn("stdout", json.dumps(report))
            with self.assertRaises(ValueError):
                self.report(case, summary, code=0)
            with self.assertRaises(ValueError):
                self.report(case, self.summary, code=0)

    def test_unobserved_names_are_not_assumed_to_have_failed(self):
        for status, code in (("interrupted", 143), ("error", 2)):
            report = self.report(self.case, dict(self.summary, status=status, selected=2, not_run=1),
                                 code=code, names=self.names + ["audit.testEmptyLog"])
            self.assertEqual(report["status"], status)
            self.assertEqual(report["missing"], ["audit.testEmptyLog"])
            self.assertEqual(report["failures"], [])
        report = self.report(self.case, self.summary, code=0, names=["wrong.testLogFile"])
        self.assertEqual(report["status"], "selection-mismatch")
        self.assertEqual(report["unexpected"], self.names)

    def test_inconsistent_failure_evidence_is_rejected(self):
        failed = dict(self.summary, status="failed", passed=0, failed=1)
        case = dict(self.case, outcome="returned-error", exit_code=1)
        self.assertEqual(self.report(case, failed, code=1)["failures"][0]["outcome"], "returned-error")
        for change in (dict(signal=11), dict(exit_code=0), dict(outcome="timeout"),
                       dict(outcome="aborted"), dict(outcome="unknown"), dict(exit_code=True)):
            with self.subTest(change=change), self.assertRaises(ValueError):
                self.report(dict(case, **change), failed, code=1)

    def test_explicit_exit_never_proves_normal_return(self):
        failed = dict(self.summary, status="failed", passed=0, failed=1)
        for code in (0, 1, 255):
            case = dict(self.case, outcome="exited", exit_code=code)
            failure = self.report(case, failed, code=1)["failures"][0]
            self.assertEqual((failure["outcome"], failure["exit_code"]), ("exited", code))
            with self.assertRaises(ValueError):
                self.check(case, self.summary)
        for change in (dict(exit_code=None, signal=9), dict(timeout_seconds=1)):
            with self.assertRaises(ValueError):
                self.report(dict(case, **change), failed, code=1)

    def test_interrupted_listing_does_not_imply_execution(self):
        partial = dict(self.summary, status="interrupted", not_run=1)
        listing = self.report(event("listed", name=self.names[0]),
                              dict(partial, mode="list", passed=0), code=130)
        running = self.report(self.case, dict(partial, selected=2), code=130)
        self.assertEqual((listing["mode"], running["mode"]), ("list", "run"))
        self.assertEqual((listing["passed"], running["passed"]), (0, 1))
