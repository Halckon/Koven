"""The broad M1 screen must not substitute for observed K02 repair costs."""
import unittest
from contextlib import redirect_stderr
from io import StringIO
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from scripts.tests.test_v2_m1_k01_audit import SAMPLE_NUMSTAT
from scripts import v2_m1_k01_audit as audit


class K02CostTests(unittest.TestCase):
    def setUp(self):
        self.report = audit.audit_commits(
            audit.parse_git_numstat_text(SAMPLE_NUMSTAT), rev_range="base..head", threshold=0.5
        )
        self.rows = [
            {"sha": n * 40, "scope": "excluded", "reason": "outside whole moves"}
            for n in "123"
        ]
        self.data = {"range": self.report.rev_range, "fixes": self.rows, "overhead_minutes": None}

    def review(self):
        return audit.review_k02(self.report, self.data)

    def test_auto_screen_cannot_supply_k02_evidence(self):
        self.assertEqual(self.report.m1_gate_status, "PROCEED_K01_REVIEW")
        self.assertEqual(self.review()["matched"], 0)
        self.assertIsNone(self.review()["net_minutes"])
        self.assertEqual(self.review()["status"], "NO_MATCHED_REPAIRS")

    def test_missing_cost_is_not_free_and_overhead_is_charged_once(self):
        row = self.rows[0]
        row.update(scope="matched", reason="same repair", legacy_minutes=22, candidate_minutes=None)
        self.data["overhead_minutes"] = 6
        self.assertIsNone(self.review()["net_minutes"])
        row["candidate_minutes"] = 17
        self.data["overhead_minutes"] = None
        self.assertIsNone(self.review()["net_minutes"])
        self.data["overhead_minutes"] = 6
        self.assertEqual(self.review()["net_minutes"], -1)
        row["candidate_minutes"] = 11
        self.assertEqual(self.review()["net_minutes"], 5)

    def test_duplicate_cost_field_is_not_a_price_override(self):
        with TemporaryDirectory() as directory:
            path = Path(directory) / "costs.json"
            path.write_bytes(b'{"overhead_minutes":60,"overhead_minutes":0}')
            err = StringIO()
            with patch.object(audit, "run_git_numstat", return_value=SAMPLE_NUMSTAT), \
                    patch.object(audit.subprocess, "check_output", return_value="a"*40), \
                    redirect_stderr(err), self.assertRaises(SystemExit) as exc:
                audit.main(["--range", "base..head", "--k02-review", str(path)])
            self.assertEqual(exc.exception.code, 2)
            self.assertIn("duplicate JSON field", err.getvalue())

    def test_same_fix_population_does_not_bind_the_whole_window(self):
        self.data["range"] = "base..earlier"
        with self.assertRaisesRegex(ValueError, "window"):
            self.review()

    def test_wrong_window_duplicate_or_invented_savings_rejected(self):
        matched = dict(self.rows[0], scope="matched", legacy_minutes=4, candidate_minutes=2)
        for rows in (self.rows[:-1], self.rows + self.rows[:1],
                     [dict(matched, sha="f"*40), *self.rows[1:]],
                     [self.rows[0], dict(matched, sha="2"*40), self.rows[2]],
                     [dict(matched, reason=" "), *self.rows[1:]],
                     [dict(matched, legacy_minutes=True), *self.rows[1:]],
                     [dict(matched, candidate_minutes=-1), *self.rows[1:]]):
            self.data["fixes"] = rows
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                self.review()
