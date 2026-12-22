#!/usr/bin/env python3
"""Unit tests for scripts/check_ownership_k02_shadow.py."""

import os
from pathlib import Path
import stat
import sys
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parents[1]
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

import check_ownership_k02_shadow as gate  # noqa: E402


FAKE_CLI = """#!/usr/bin/env python3
import os, sys
source = open(sys.argv[2], encoding="utf-8").read()
if "CRASH" in source:
    sys.stderr.write("thread 'main' panicked at fake\\n")
    raise SystemExit(101)
if os.environ.get("KOVEN_OWNERSHIP_SHADOW_K02") == "1" and "REPORT:" in source:
    sys.stderr.write(source.split("REPORT:\\n", 1)[1])
raise SystemExit(0)
"""


class CheckOwnershipK02ShadowTest(unittest.TestCase):
    def test_parse_valid_and_not_compared(self):
        self.assertIsNone(gate.parse("ordinary diagnostic\n"))
        nc = gate.parse("ownership-shadow-k02: not compared (no ordinary ownership check ran)\n")
        self.assertTrue(nc.not_compared)

        report = gate.parse(
            "ownership-shadow-k02: functions=4 agree_diag=1 agree_cleanup=1 divergences=1 out_of_scope=1 frontend_unsupported=0\n"
            "ownership-shadow-k02: a.ko:1:1 bad diag-count-differs kernel=2 frontend=1\n"
            "ownership-shadow-k02: a.ko:5:1 skip out-of-scope k02: no tracked move-only locals\n"
        )
        self.assertEqual(report.functions, 4)
        self.assertEqual(report.agree_diag, 1)
        self.assertEqual(report.agree_cleanup, 1)
        self.assertEqual(len(report.divergences), 1)
        self.assertEqual(report.out_of_scope, 1)

    def test_parse_rejects_mismatched_counts_or_unknown_lines(self):
        with self.assertRaises(ValueError):
            gate.parse(
                "ownership-shadow-k02: functions=2 agree_diag=0 agree_cleanup=0 divergences=0 out_of_scope=0 frontend_unsupported=0\n"
            )
        with self.assertRaises(ValueError):
            gate.parse(
                "ownership-shadow-k02: functions=1 agree_diag=0 agree_cleanup=0 divergences=1 out_of_scope=0 frontend_unsupported=0\n"
                "ownership-shadow-k02: a.ko:1:1 f unknown-kind x\n"
            )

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
                "REPORT:\n"
                "ownership-shadow-k02: functions=2 agree_diag=1 agree_cleanup=1 divergences=0 out_of_scope=0 frontend_unsupported=0\n",
                encoding="utf-8",
            )
            (root / "div.ko").write_text(
                "REPORT:\n"
                "ownership-shadow-k02: functions=1 agree_diag=0 agree_cleanup=0 divergences=1 out_of_scope=0 frontend_unsupported=0\n"
                "ownership-shadow-k02: div.ko:1:1 f cleanup-differs kernel_lex=[] frontend_lex=[] kernel_imm=[] frontend_imm=[]\n",
                encoding="utf-8",
            )
            (root / "boom.ko").write_text("CRASH\n", encoding="utf-8")

            totals, failures = gate.check(cli, ["ok.ko"], root, jobs=1)
            self.assertEqual(totals.agree_diag, 1)
            self.assertEqual(totals.agree_cleanup, 1)
            self.assertEqual(failures, [])

            _, failures = gate.check(cli, ["ok.ko", "div.ko", "boom.ko"], root, jobs=2)
            self.assertEqual(len(failures), 2)
            self.assertTrue(any("cleanup-differs" in f for f in failures))
            self.assertTrue(any("crashed" in f for f in failures))


if __name__ == "__main__":
    unittest.main()
