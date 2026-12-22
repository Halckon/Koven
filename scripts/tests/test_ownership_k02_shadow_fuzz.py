#!/usr/bin/env python3
"""Unit tests for scripts/ownership_k02_shadow_fuzz.py."""

from pathlib import Path
import stat
import sys
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parents[1]
if str(SCRIPTS) not in sys.path:
    sys.path.insert(0, str(SCRIPTS))

import ownership_k02_shadow_fuzz as k02_fuzz  # noqa: E402


FAKE_CLI = """#!/usr/bin/env python3
import os, sys
if os.environ.get("KOVEN_OWNERSHIP_SHADOW_K02") != "1":
    raise SystemExit(2)
source = open(sys.argv[2], encoding="utf-8").read()
if "k02_s1.ko" in sys.argv[2]:
    sys.stderr.write(
        "ownership-shadow-k02: functions=2 agree_diag=0 agree_cleanup=1 divergences=1 out_of_scope=0 frontend_unsupported=0\\n"
        "ownership-shadow-k02: k02_s1.ko:1:1 f diag-count-differs kernel=2 frontend=1\\n"
    )
else:
    sys.stderr.write(
        "ownership-shadow-k02: functions=2 agree_diag=1 agree_cleanup=1 divergences=0 out_of_scope=0 frontend_unsupported=0\\n"
    )
raise SystemExit(0)
"""


class OwnershipK02ShadowFuzzTest(unittest.TestCase):
    def test_program_is_deterministic_per_seed(self):
        self.assertEqual(k02_fuzz.program(42), k02_fuzz.program(42))
        self.assertNotEqual(k02_fuzz.program(42), k02_fuzz.program(43))
        self.assertIn("class Handle", k02_fuzz.program(0))
        self.assertIn("fun f(own a: Handle, own b: Pure)", k02_fuzz.program(0))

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
            self.assertEqual(stats["agree_cleanup"], 2)
            self.assertEqual(len(failures), 1)
            self.assertTrue((keep / "k02_s1.ko").is_file())


if __name__ == "__main__":
    unittest.main()
