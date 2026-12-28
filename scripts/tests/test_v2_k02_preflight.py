"""The fixed K02 replay can pass while the actual candidate must remain on hold."""
from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from scripts import v2_m1_k01_audit as audit
from scripts.tests.test_v2_m1_k01_audit import SAMPLE_NUMSTAT


GAP = ("K02_REPLAY required=7 excluded=5 cleanup=4 rejected=2 "
       "missing=k02_cases/rejected.ko#take admitted=false")
COMPLETE = "K02_REPLAY required=7 excluded=5 cleanup=5 rejected=2 missing=- admitted=true"


class PreflightTests(unittest.TestCase):
    def invoke(self, receipt, *, measured=False, output="--json", threshold="0.5"):
        start, end = "a" * 40, "b" * 40
        window = f"{start}..{end}"
        fixes = [{"sha": n * 40, "scope": "excluded", "reason": "outside K02"} for n in "123"]
        if measured:
            fixes[0].update(scope="matched", legacy_minutes=20, candidate_minutes=10)
        ledger = {"range": window, "fixes": fixes, "overhead_minutes": 3}
        out, err = StringIO(), StringIO()
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "ledger.json"
            path.write_text(json.dumps(ledger))
            with patch.object(audit, "run_git_numstat", return_value=SAMPLE_NUMSTAT), \
                    patch.object(audit.subprocess, "check_output", side_effect=[start, end, "", receipt]) as run, \
                    redirect_stdout(out), redirect_stderr(err):
                try:
                    code = audit.main(["--k02-preflight", "--range", window, "--k02-review", str(path),
                                       "--threshold", threshold, output])
                except SystemExit as exc:
                    code = exc.code
                self.assertIsNotNone(run.call_args, err.getvalue())
                command = run.call_args.args[0]
                self.assertEqual(command[:2], ["cargo", "test"])
                for token in ("--offline", "--locked", "--exact", "--show-output", "k02_eligibility",
                              "equivalence::all_required_rows_keep_the_original_unit_gap_visible"):
                    self.assertIn(token, command)
        return code, out.getvalue(), err.getvalue()

    def test_passed_replay_with_a_known_gap_is_a_hold(self):
        code, output, _ = self.invoke(f"running 1 test\n{GAP}\ntest result: ok.\n")
        self.assertEqual(code, 1)
        report = json.loads(output)
        self.assertEqual(report["m1_gate_status"], "PROCEED_K01_REVIEW")
        check = report["k02_preflight"]
        self.assertEqual(check["status"], "HOLD")
        self.assertEqual(check["reasons"], ["NO_MATCHED_REPAIRS", "MISSING_UNIT_DROPS"])
        self.assertEqual(check["replay"]["missing"], ["k02_cases/rejected.ko#take"])
        code, markdown, _ = self.invoke(GAP, measured=True, output="--markdown")
        self.assertEqual(code, 1)
        self.assertIn("k02_cases/rejected.ko#take", markdown)
        self.assertIn("MISSING_UNIT_DROPS", markdown)

    def test_positive_costs_and_replay_never_grant_production_authority(self):
        for measured, threshold, expected in [(False, "0.5", 1), (True, "1", 1), (True, "0.5", 0)]:
            with self.subTest(measured=measured, threshold=threshold):
                code, output, _ = self.invoke(COMPLETE, measured=measured, threshold=threshold)
                self.assertEqual(code, expected)
                check = json.loads(output)["k02_preflight"]
                self.assertEqual(check["status"], "HOLD" if expected else "MANUAL_REVIEW")
                self.assertIs(check["production_authorized"], False)

    def test_malformed_or_failed_replay_never_returns_a_decision(self):
        for receipt in ("running 0 tests", GAP + "\n" + GAP, GAP.replace("false", "true"),
                        GAP.replace("rejected.ko#take", "excluded.ko#field"),
                        GAP.replace("rejected.ko#take", "rejected.ko#repeatedMove"),
                        GAP.replace("rejected.ko#take", "unknown.ko#take"),
                        GAP.replace("cleanup=4", "cleanup=5"), COMPLETE.replace("excluded=5", "excluded=0"),
                        COMPLETE.replace("required=7", "required=6").replace("cleanup=5", "cleanup=4"),
                        GAP.replace("cleanup=4", "cleanup=3").replace("#take", "#take,k02_cases/rejected.ko#take"),
                        subprocess.CalledProcessError(101, ["cargo", "test"])):
            with self.subTest(receipt=receipt):
                code, output, err = self.invoke(receipt)
                self.assertEqual(code, 2)
                self.assertEqual(output, "")
                self.assertIn("replay", err.lower())

    def test_preflight_rejects_bad_inputs_before_launching_cargo(self):
        for args in ([], ["--k02-review", "ledger", "--threshold", "nan"]):
            with self.subTest(args=args), patch.object(audit.subprocess, "check_output") as run, \
                    redirect_stderr(StringIO()), self.assertRaises(SystemExit) as exc:
                audit.main(["--k02-preflight", *args])
            self.assertEqual(exc.exception.code, 2)
            run.assert_not_called()

    def test_unreadable_commit_history_is_not_an_evidence_hold(self):
        with patch.object(audit.subprocess, "check_output", side_effect=["a"*40, "b"*40, ""]), \
                patch.object(audit, "run_git_numstat", side_effect=subprocess.CalledProcessError(128, "git log")), \
                redirect_stderr(StringIO()), self.assertRaises(SystemExit) as exc:
            audit.main(["--range", "base..head", "--k02-review", "ledger", "--k02-preflight"])
        self.assertEqual(exc.exception.code, 2)
