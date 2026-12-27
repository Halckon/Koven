#!/usr/bin/env python3
"""Unit tests for scripts/ownership_k02_shadow_fuzz.py."""

from pathlib import Path
import json
import stat
import sys
import tempfile
import unittest
from subprocess import CompletedProcess, TimeoutExpired
from unittest.mock import patch

SCRIPTS = Path(__file__).resolve().parents[1]
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

import ownership_k02_shadow_fuzz as k02_fuzz  # noqa: E402


FAKE_CLI = """#!/usr/bin/env python3
import json, os, sys
if os.environ.get("KOVEN_OWNERSHIP_SHADOW_K02") != "1":
    raise SystemExit(2)
source = open(sys.argv[-1], encoding="utf-8").read()
if "k02_s1.ko" in sys.argv[-1]:
    sys.stderr.write(
        "ownership-shadow-k02: functions=2 agree_diag=0 agree_cleanup=1 without_unit_drops=0 divergences=1 out_of_scope=0 frontend_unsupported=0\\n"
        "ownership-shadow-k02: k02_s1.ko:1:1 f diag-count-differs kernel=2 frontend=1\\n"
    )
else:
    sys.stderr.write(
        "ownership-shadow-k02: functions=6 agree_diag=1 agree_cleanup=0 without_unit_drops=4 divergences=0 out_of_scope=1 frontend_unsupported=0\\n"
        f"ownership-shadow-k02: {sys.argv[-1]}:8:1 main out-of-scope k02: no tracked move-only locals\\n"
    )
    print(json.dumps({"schema": "koven.diagnostic", "version": 1, "severity": "error", "code": "L0131",
                      "primary": {"source": sys.argv[-1], "start": {"line": 7}}}), file=sys.stderr)
raise SystemExit(1)
"""


class OwnershipK02ShadowFuzzTest(unittest.TestCase):
    def test_program_is_deterministic_per_seed(self):
        self.assertEqual(k02_fuzz.program(42), k02_fuzz.program(42))
        self.assertNotEqual(k02_fuzz.program(42), k02_fuzz.program(43))
        self.assertIn("class Handle", k02_fuzz.program(0))
        self.assertIn("fun f(own a: Handle, own b: Pure)", k02_fuzz.program(0))

    def test_other_functions_cannot_mask_an_uncompared_seed(self):
        head = ("ownership-shadow-k02: functions=6 agree_diag=0 agree_cleanup=5 without_unit_drops=0 "
                "divergences=0 out_of_scope=1 frontend_unsupported=0\n")
        detail = "ownership-shadow-k02: k02_s0.ko:8:1 main out-of-scope k02: no tracked move-only locals\n"
        good = head + detail
        skipped = "ownership-shadow-k02: not compared (no ordinary ownership check ran)\n"
        bad = [
            (0, ""), (1, skipped), (2, good), (1, good),
            (0, good.replace("k02_s0.ko", "foreign.ko")),
            (0, good.replace("agree_cleanup=5 without_unit_drops=0",
                             "agree_cleanup=0 without_unit_drops=5")),
            (0, good.replace("main out-of-scope", "f out-of-scope")),
            (0, good.replace("functions=6", "functions=5").replace("cleanup=5", "cleanup=4")),
            (0, head.replace("out_of_scope=1 frontend_unsupported=0",
                             "out_of_scope=0 frontend_unsupported=1")),
        ]
        reports = [
            CompletedProcess([], code, "", text.replace("k02_s0.ko", f"k02_s{i}.ko"))
            for i, (code, text) in enumerate([(0, good), *bad])
        ]
        with tempfile.TemporaryDirectory() as tmp, patch.object(k02_fuzz.gate, "run_one", side_effect=reports):
            saved = Path(tmp) / "failed"
            stats, _, failures = k02_fuzz.fuzz(Path("kovenc"), range(len(reports)), 1, saved)
            self.assertEqual(len(failures), len(bad))
            self.assertEqual((stats["no_report"], stats["not_compared"]), (1, 1))
            self.assertEqual(stats["target_accepted"], 1)
            self.assertEqual(stats["target_rejected"], 0)
            self.assertFalse((saved / "k02_s0.ko").exists())
            for i in range(1, len(reports)):
                self.assertEqual((saved / f"k02_s{i}.ko").read_text(), k02_fuzz.program(i))

    def test_rejected_target_requires_diagnostics_in_this_seed_and_function(self):
        head = ("ownership-shadow-k02: functions=6 agree_diag=1 agree_cleanup=0 without_unit_drops=4 "
                "divergences=0 out_of_scope=1 frontend_unsupported=0\n"
                "ownership-shadow-k02: x.ko:8:1 main out-of-scope k02: no tracked move-only locals\n")
        def error(name, line):
            return json.dumps({"schema": "koven.diagnostic", "version": 1, "severity": "error", "code": "L0131",
                               "primary": {"source": name, "start": {"line": line}}}) + "\n"

        valid = error("x.ko", 7)
        for errors in ("", error("x.ko", 3), error("other.ko", 7), error("x.ko", 7.0),
                       valid.replace("koven.diagnostic", "bad"), valid.replace("L0131", "L0001"),
                       valid.replace('"version": 1', '"version": true'),
                       error("x.ko", 7) + error("x.ko", 3)):
            result = CompletedProcess([], 1, "", head + errors)
            with self.subTest(errors=errors), patch.object(k02_fuzz.gate, "run_one", return_value=result):
                self.assertEqual(k02_fuzz.judge(Path("cli"), "x.ko", Path("."), {})[0], "failure")

    def test_clean_exit_must_not_hide_invalid_protocol(self):
        head = ("ownership-shadow-k02: functions=6 agree_diag=0 agree_cleanup=5 without_unit_drops=0 "
                "divergences=0 out_of_scope=1 frontend_unsupported=0\n"
                "ownership-shadow-k02: x.ko:8:1 main out-of-scope k02: no tracked move-only locals\n")
        for stdout, extra in (("unexpected", ""), ("", '{"severity": "bogus"}')):
            result = CompletedProcess([], 0, stdout, head + extra)
            with self.subTest(stdout=stdout), patch.object(k02_fuzz.gate, "run_one", return_value=result):
                self.assertEqual(k02_fuzz.judge(Path("cli"), "x.ko", Path("."), {})[0], "failure")

    def test_transport_failure_preserves_siblings_and_the_failed_seed(self):
        normal = ("ownership-shadow-k02: functions=6 agree_diag=0 agree_cleanup=5 without_unit_drops=0 "
                  "divergences=0 out_of_scope=1 frontend_unsupported=0\n"
                  "ownership-shadow-k02: k02_s1.ko:8:1 main out-of-scope k02: no tracked move-only locals\n")
        outcomes = [
            CompletedProcess([], 101, "", "panicked at"),
            CompletedProcess([], 0, "", normal),
            TimeoutExpired(["kovenc"], 120),
            OSError("cannot launch"),
            UnicodeError("bad stderr"),
            CompletedProcess([], 1, "", ""),
        ]
        with tempfile.TemporaryDirectory() as tmp, patch.object(k02_fuzz.gate, "run_one", side_effect=outcomes):
            saved = Path(tmp) / "kept"
            stats, _, failures = k02_fuzz.fuzz(Path("kovenc"), range(6), 1, saved)
            self.assertEqual((stats["programs"], stats["target_accepted"], len(failures)), (6, 1, 5))
            self.assertEqual({p.name for p in saved.iterdir()}, {f"k02_s{i}.ko" for i in [0, 2, 3, 4, 5]})

    def test_fuzz_keeps_failing_seed_and_aggregates_counts(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            cli = root / "fake_kovenc.py"
            cli.write_text(FAKE_CLI, encoding="utf-8")
            cli.chmod(cli.stat().st_mode | stat.S_IXUSR)
            keep = root / "kept"

            stats, _, failures = k02_fuzz.fuzz(cli, [0, 1, 2], jobs=2, keep=keep)
            self.assertEqual(stats["programs"], 3)
            self.assertEqual(stats["agree_diag"], 2)
            self.assertEqual(stats["agree_cleanup"], 0)
            self.assertEqual(stats["without_unit_drops"], 8)
            self.assertEqual(stats["target_rejected"], 2)
            self.assertEqual(len(failures), 1)
            self.assertTrue((keep / "k02_s1.ko").is_file())


if __name__ == "__main__":
    unittest.main()
