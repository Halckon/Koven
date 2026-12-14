"""SPEC-0976：所有权影子随机差分。生成须按种子确定；分歧、崩溃必须失败并留下可复现的源码；
范围外按原因计数。"""
from pathlib import Path
import stat
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import ownership_shadow_fuzz as fuzz  # noqa: E402

# 假 CLI：按文件名决定报告。s1 分歧、s2 崩溃、其余一致且带一个范围外函数。
FAKE_CLI = """#!/usr/bin/env python3
import os, sys
name = sys.argv[2]
if os.environ.get('KOVEN_OWNERSHIP_SHADOW') != '1':
    sys.exit(0)
if name == 's2.ko':
    sys.stderr.write("thread 'main' panicked at x\\n")
    sys.exit(101)
if name == 's1.ko':
    sys.stderr.write("ownership-shadow: functions=1 agree=0 divergences=1 out_of_scope=0 frontend_unsupported=0\\n"
                     "ownership-shadow: s1.ko:1:1 f span-differs kernel=s1.ko:1:2 frontend=s1.ko:1:3\\n")
    sys.exit(1)
sys.stderr.write("ownership-shadow: functions=2 agree=1 divergences=0 out_of_scope=1 frontend_unsupported=0\\n"
                 f"ownership-shadow: {name}:1:1 f out-of-scope general: lambda\\n")
sys.exit(0)
"""


def fake_cli(root):
    cli = root / "kovenc"
    cli.write_text(FAKE_CLI)
    cli.chmod(cli.stat().st_mode | stat.S_IEXEC)
    return cli


class ProgramTest(unittest.TestCase):
    def test_programs_are_deterministic_per_seed(self):
        self.assertEqual(fuzz.program(7), fuzz.program(7))
        self.assertNotEqual(fuzz.program(7), fuzz.program(8))

    def test_program_has_the_prelude_and_one_function_under_test(self):
        source = fuzz.program(3)
        self.assertTrue(source.startswith(fuzz.PRELUDE))
        self.assertEqual(source.count("\nfun f("), 1)


class FuzzTest(unittest.TestCase):
    def test_divergence_and_crash_fail_and_keep_their_sources(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            keep = root / "kept"
            stats, reasons, failures = fuzz.fuzz(fake_cli(root), range(0, 4), 2, keep)
            self.assertEqual(sorted(f.split(":")[0] for f in failures), ["s1.ko", "s2.ko"])
            self.assertEqual(sorted(p.name for p in keep.iterdir()), ["s1.ko", "s2.ko"])
            self.assertEqual((keep / "s1.ko").read_text(), fuzz.program(1))
        self.assertEqual((stats["programs"], stats["agree"], stats["out_of_scope"]), (4, 2, 2))
        self.assertEqual(reasons, {"general: lambda": 2})


if __name__ == "__main__":
    unittest.main()
