#!/usr/bin/env python3
"""Unit tests for scripts/check_ownership_k02_shadow.py."""

import os
from pathlib import Path
from subprocess import CompletedProcess, TimeoutExpired
from unittest.mock import patch
import stat
import sys
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parents[1]
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

import check_ownership_k02_shadow as gate  # noqa: E402


GENERAL = "ownership-shadow: functions=2 agree=2 divergences=0 out_of_scope=0 frontend_unsupported=0\n"
CLEAN = ("ownership-shadow-k02: functions=2 agree_diag=0 agree_cleanup=2 without_unit_drops=0 "
         "divergences=0 out_of_scope=0 frontend_unsupported=0\n")
SKIPPED = ("ownership-shadow: not compared (no ordinary ownership check ran)\n"
           "ownership-shadow-k02: not compared (no ordinary ownership check ran)\n")
EMPTY = (GENERAL.replace("functions=2 agree=2", "functions=0 agree=0")
         + CLEAN.replace("functions=2", "functions=0").replace("cleanup=2", "cleanup=0"))


FAKE_CLI = """#!/usr/bin/env python3
import os, sys
source = open(sys.argv[2], encoding="utf-8").read()
if "CRASH" in source:
    sys.stderr.write("thread 'main' panicked at fake\\n")
    raise SystemExit(101)
if os.environ.get("KOVEN_OWNERSHIP_SHADOW") != "1":
    raise SystemExit(2)
if os.environ.get("KOVEN_OWNERSHIP_SHADOW_K02") == "1" and "REPORT:" in source:
    sys.stderr.write(source.split("REPORT:\\n", 1)[1])
raise SystemExit(1 if "REJECT" in source else 0)
"""


class CheckOwnershipK02ShadowTest(unittest.TestCase):
    def scan(self, outcomes, root=Path(".")):
        with patch.object(gate, "run_one", side_effect=outcomes.values()) as runner:
            totals, failures = gate.check(Path("cli"), list(outcomes), root)
        self.assertEqual(runner.call_count, len(outcomes))
        return totals, failures

    def test_a_good_file_cannot_hide_missing_empty_or_uncompared_neighbors(self):
        known = "crates/lang-codegen/tests/fixtures/net0_c5/borrowed_receiver_caller.ko"
        package = "crates/lang-codegen/tests/fixtures/unit-generic-enum-0321/two_instances.ko"
        thread = "scripts/tests/fixtures/t1_acceptance/drain_cloned_senders.ko"
        outcomes = {
            "good.ko": CompletedProcess([], 0, "", GENERAL + CLEAN),
            known: CompletedProcess([], 1, "", SKIPPED),
            package: CompletedProcess([], 1, "", "error[L0146]"),
            "missing.ko": CompletedProcess([], 1, "", "error[L0146]"),
            "empty.ko": CompletedProcess([], 0, "", EMPTY),
            known.replace("caller", "neighbor"): CompletedProcess([], 1, "", SKIPPED),
            thread: CompletedProcess([], 0, "", SKIPPED),
        }
        totals, failures = self.scan(outcomes)
        self.assertEqual([f.split(":")[0] for f in failures], list(outcomes)[3:])
        self.assertEqual((totals.no_report, totals.not_compared, totals.empty), (2, 3, 1))
        self.assertEqual(totals.skipped[:2], [(known, "not_compared", 1), (package, "no_report", 1)])
        outcomes[known], outcomes[package] = outcomes[package], outcomes[known]
        self.assertEqual(len(self.scan(outcomes)[1]), 6)

    def test_paired_scan_checks_each_file_before_adding_its_function_count(self):
        one = GENERAL.replace("functions=2 agree=2", "functions=1 agree=1")
        three = GENERAL.replace("functions=2 agree=2", "functions=3 agree=3")
        divergence = (GENERAL.replace("agree=2 divergences=0", "agree=1 divergences=1")
                      + "ownership-shadow: x.ko:2:1 f silent-loss frontend=x.ko:2:1\n")
        outcomes = {
            "ok.ko": CompletedProcess([], 0, "", GENERAL + CLEAN),
            "k02-only.ko": CompletedProcess([], 0, "", CLEAN),
            "old-only.ko": CompletedProcess([], 0, "", GENERAL),
            "small.ko": CompletedProcess([], 0, "", one + CLEAN),
            "large.ko": CompletedProcess([], 0, "", three + CLEAN),
            "split.ko": CompletedProcess([], 0, "", SKIPPED.splitlines(True)[0] + CLEAN),
            "general-diff.ko": CompletedProcess([], 0, "", divergence + CLEAN),
        }
        totals, failures = self.scan(outcomes)
        self.assertEqual([f.split(":")[0] for f in failures], list(outcomes)[1:])
        self.assertEqual((totals.functions, totals.agree_cleanup), (2, 2))

    def test_unverified_process_cannot_hide_behind_an_allowed_path(self):
        package = "crates/lang-codegen/tests/fixtures/unit-generic-enum-0321/two_instances.ko"
        empty = "crates/lang-frontend/tests/fixtures/phase2/type-pass/nominal-interfaces.ko"
        outcomes = {
            "good.ko": CompletedProcess([], 0, "", GENERAL + CLEAN),
            package: CompletedProcess([], 0, "", ""),
            empty: CompletedProcess([], 2, "", EMPTY),
            "crates/lang-codegen/tests/fixtures/net0_c5/borrowed_receiver_caller.ko":
                CompletedProcess([], 0, "", SKIPPED),
            "crates/lang-cli/tests/fixtures/single_file_analysis/success.ko":
                CompletedProcess([], 1, "", SKIPPED),
            "unexpected.ko": CompletedProcess([], 0, "garbage", GENERAL + CLEAN),
        }
        totals, failures = self.scan(outcomes)
        self.assertEqual([f.split(":")[0] for f in failures], list(outcomes)[1:])
        self.assertEqual(totals.functions, 2)
        self.assertEqual(totals.exit_2_with_report, [empty])

    def test_only_early_negative_fixtures_with_diagnostics_can_be_skipped(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            prefix = "crates/lang-frontend/tests/fixtures"
            early = f"{prefix}/phase2/type-fail/new.ko"
            late = f"{prefix}/phase3/ownership-fail/new.ko"
            for name in [early, late]:
                fixture = (root / name).with_suffix(".diag")
                fixture.parent.mkdir(parents=True)
                fixture.write_text("L0047\t16\t19\n", encoding="utf-8")
            outcomes = {
                "ok.ko": CompletedProcess([], 0, "", GENERAL + CLEAN),
                early: CompletedProcess([], 1, "", SKIPPED),
                late: CompletedProcess([], 1, "", SKIPPED),
                early.replace("new", "missing"): CompletedProcess([], 1, "", SKIPPED),
            }
            totals, failures = self.scan(outcomes, root)
            self.assertEqual(len(totals.skipped), 3)
            self.assertEqual([f.split(":")[0] for f in failures], list(outcomes)[2:])

    def test_same_function_count_cannot_hide_a_different_unsupported_count(self):
        unsupported = GENERAL.replace("agree=2", "agree=1").replace("unsupported=0", "unsupported=1")
        outcomes = {"ok.ko": CompletedProcess([], 0, "", GENERAL + CLEAN),
                    "bad.ko": CompletedProcess([], 0, "", unsupported + CLEAN)}
        totals, failures = self.scan(outcomes)
        self.assertEqual(len(failures), 1)
        self.assertEqual(totals.functions, 2)

    def test_timeout_or_launch_error_does_not_erase_the_other_file_results(self):
        outcomes = {
            "slow.ko": TimeoutExpired("kovenc", 120),
            "ok.ko": CompletedProcess([], 0, "", GENERAL + CLEAN),
            "bad.ko": UnicodeError("bad bytes"),
            "lost.ko": OSError("cannot launch"),
        }
        totals, failures = self.scan(outcomes)
        self.assertEqual((totals.files, totals.agree_cleanup), (4, 2))
        self.assertEqual([f.split(":")[0] for f in failures], ["slow.ko", "bad.ko", "lost.ko"])

    def test_parse_valid_and_not_compared(self):
        self.assertIsNone(gate.parse("ordinary diagnostic\n"))
        nc = gate.parse("ownership-shadow-k02: not compared (no ordinary ownership check ran)\n")
        self.assertTrue(nc.not_compared)

        report = gate.parse(
            "ownership-shadow-k02: functions=4 agree_diag=1 agree_cleanup=0 without_unit_drops=1 divergences=1 out_of_scope=1 frontend_unsupported=0\n"
            "ownership-shadow-k02: a.ko:1:1 bad diag-count-differs kernel=2 frontend=1\n"
            "ownership-shadow-k02: a.ko:5:1 skip out-of-scope k02: no tracked move-only locals\n"
        )
        self.assertEqual(report.functions, 4)
        self.assertEqual(report.agree_diag, 1)
        self.assertEqual(report.agree_cleanup, 0)
        self.assertEqual(report.without_unit_drops, 1)
        self.assertEqual(len(report.divergences), 1)
        self.assertEqual(report.out_of_scope, 1)

    def test_parse_rejects_mismatched_counts_or_unknown_lines(self):
        with self.assertRaises(ValueError):
            gate.parse(
                "ownership-shadow-k02: functions=2 agree_diag=0 agree_cleanup=0 without_unit_drops=0 divergences=0 out_of_scope=0 frontend_unsupported=0\n"
            )
        with self.assertRaises(ValueError):
            gate.parse(
                "ownership-shadow-k02: functions=1 agree_diag=0 agree_cleanup=0 without_unit_drops=0 divergences=1 out_of_scope=0 frontend_unsupported=0\n"
                "ownership-shadow-k02: a.ko:1:1 f unknown-kind x\n"
            )

    def test_unpublished_cleanups_cannot_be_counted_as_checked(self):
        prefix = "ownership-shadow-k02: functions=2 "
        rest = " divergences=0 out_of_scope=0 frontend_unsupported=0"
        for counts in (
            "agree_diag=1 agree_cleanup=1",  # 旧版汇总无法区分清理。
            "agree_diag=1 agree_cleanup=1 without_unit_drops=0",
            "agree_diag=0 agree_cleanup=1 without_unit_drops=1",
            "agree_diag=0 agree_cleanup=0 without_unit_drops=1",
        ):
            with self.subTest(counts=counts), self.assertRaises(ValueError):
                gate.parse(prefix + counts + rest)
        with self.assertRaises(ValueError):
            gate.parse(prefix + "agree_diag=0 agree_cleanup=1 without_unit_drops=0"
                       + rest.replace("frontend_unsupported=0", "frontend_unsupported=1"))
        report = gate.parse(prefix + "agree_diag=0 agree_cleanup=0 without_unit_drops=2" + rest)
        self.assertEqual((report.agree_cleanup, report.without_unit_drops), (0, 2))

    def test_deferred_unit_records_exit_two_but_supplies_no_cleanup_evidence(self):
        header = ("ownership-shadow-k02: functions=2 agree_diag=0 agree_cleanup=0 without_unit_drops=2 "
                  "divergences=0 out_of_scope=0 frontend_unsupported=0\n")
        result = CompletedProcess([], 2, "", GENERAL + header + "error: deferred codegen facts\n")
        with patch.object(gate, "run_one", return_value=result):
            totals, failures = gate.check(Path("cli"), ["deferred.ko"], Path("."))
        self.assertEqual(totals.exit_2_with_report, ["deferred.ko"])
        self.assertEqual((totals.agree_cleanup, totals.without_unit_drops), (0, 2))
        self.assertEqual(len(failures), 1)
        self.assertIn("no verified diagnostics or cleanup", failures[0])

    def test_process_result_must_support_the_evidence_before_aggregation(self):
        def result(status, diag, cleanup, missing, error=""):
            header = (f"ownership-shadow-k02: functions=2 agree_diag={diag} agree_cleanup={cleanup} "
                      f"without_unit_drops={missing} divergences=0 out_of_scope=1 frontend_unsupported=0\n"
                      "ownership-shadow-k02: x.ko:1:1 f out-of-scope unsupported\n")
            return CompletedProcess([], status, "", GENERAL + header + error)

        deferred = "error: check failed: ownership analysis contains deferred codegen facts\n"
        outcomes = {
            "rejected.ko": result(1, 0, 1, 0),
            "deferred.ko": result(2, 0, 1, 0, deferred),
            "success.ko": result(0, 1, 0, 0),
            "prepared.ko": result(0, 0, 0, 1),
            "other.ko": result(2, 0, 1, 0, "error: check failed: another operation\n"),
        }
        with patch.object(gate, "run_one", side_effect=outcomes.values()):
            totals, failures = gate.check(Path("cli"), list(outcomes), Path("."))
        self.assertEqual([f.split(":")[0] for f in failures], list(outcomes)[:3])
        self.assertEqual((totals.functions, totals.agree_diag, totals.agree_cleanup,
                          totals.without_unit_drops), (4, 0, 1, 1))

    def test_k02_environment_clears_legacy_switch(self):
        env = gate.k02_environment({"KOVEN_OWNERSHIP_SHADOW": "1", "KOVEN_OWNERSHIP_SHADOW_K02": "0"})
        self.assertNotIn("KOVEN_OWNERSHIP_SHADOW", env)
        self.assertEqual(env["KOVEN_OWNERSHIP_SHADOW_K02"], "1")

    def test_check_collects_agreements_divergences_and_crashes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            cli = root / "fake_kovenc.py"
            cli.write_text(FAKE_CLI, encoding="utf-8")
            cli.chmod(cli.stat().st_mode | stat.S_IXUSR)

            (root / "ok.ko").write_text(
                "REJECT\nREPORT:\n"
                "ownership-shadow: functions=2 agree=2 divergences=0 out_of_scope=0 frontend_unsupported=0\n"
                "ownership-shadow-k02: functions=2 agree_diag=1 agree_cleanup=0 without_unit_drops=1 divergences=0 out_of_scope=0 frontend_unsupported=0\n",
                encoding="utf-8",
            )
            (root / "div.ko").write_text(
                "REPORT:\n"
                "ownership-shadow: functions=1 agree=1 divergences=0 out_of_scope=0 frontend_unsupported=0\n"
                "ownership-shadow-k02: functions=1 agree_diag=0 agree_cleanup=0 without_unit_drops=0 divergences=1 out_of_scope=0 frontend_unsupported=0\n"
                "ownership-shadow-k02: div.ko:1:1 f cleanup-differs kernel_lex=[] frontend_lex=[] kernel_imm=[] frontend_imm=[]\n",
                encoding="utf-8",
            )
            (root / "boom.ko").write_text("CRASH\n", encoding="utf-8")

            totals, failures = gate.check(cli, ["ok.ko"], root, jobs=1)
            self.assertEqual(totals.agree_diag, 1)
            self.assertEqual(totals.agree_cleanup, 0)
            self.assertEqual(totals.without_unit_drops, 1)
            self.assertEqual(failures, [])

            _, failures = gate.check(cli, ["ok.ko", "div.ko", "boom.ko"], root, jobs=2)
            self.assertEqual(len(failures), 2)
            self.assertTrue(any("cleanup-differs" in f for f in failures))
            self.assertTrue(any("crashed" in f for f in failures))


if __name__ == "__main__":
    unittest.main()
