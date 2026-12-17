"""SPEC-0976：所有权影子随机差分。生成须按种子确定；分歧、崩溃必须失败并留下可复现的源码；
范围外按原因计数。"""
from pathlib import Path
import stat
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import ownership_shadow_fuzz as fuzz  # noqa: E402

# 假 CLI：按文件名决定报告。s1 分歧、s2 崩溃、s3 约定外退出码、s4 对照前的操作错误、s5 被测函数
# 范围外、s6 被测函数前端不支持；其余一致，前置函数 g 范围外。
FAKE_CLI = """#!/usr/bin/env python3
import os, sys
name = sys.argv[2]
if os.environ.get('KOVEN_OWNERSHIP_SHADOW') != '1':
    sys.exit(0)
if name == 's2.ko':
    sys.stderr.write("thread 'main' panicked at x\\n")
    sys.exit(101)
if name == 's3.ko':
    sys.exit(7)
if name == 's4.ko':
    sys.stderr.write("error: cannot read\\n")
    sys.exit(2)
if name == 's5.ko':
    sys.stderr.write("ownership-shadow: functions=2 agree=1 divergences=0 out_of_scope=1 frontend_unsupported=0\\n"
                     f"ownership-shadow: {name}:1:1 f out-of-scope general: loop\\n")
    sys.exit(0)
if name == 's6.ko':
    sys.stderr.write("ownership-shadow: functions=2 agree=1 divergences=0 out_of_scope=0 frontend_unsupported=1\\n")
    sys.exit(1)
if name == 's1.ko':
    sys.stderr.write("ownership-shadow: functions=1 agree=0 divergences=1 out_of_scope=0 frontend_unsupported=0\\n"
                     "ownership-shadow: s1.ko:1:1 f span-differs kernel=s1.ko:1:2 frontend=s1.ko:1:3\\n")
    sys.exit(1)
sys.stderr.write("ownership-shadow: functions=2 agree=1 divergences=0 out_of_scope=1 frontend_unsupported=0\\n"
                 f"ownership-shadow: {name}:1:1 g out-of-scope general: lambda\\n")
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

    def test_borrow_locals_inside_loops_are_rare(self):
        # SPEC-1018：循环体内（含其中的 lambda）的借用局部前端不支持，生成器只保留少量样本。
        looped = plain = 0
        for seed in range(400):
            function = fuzz.program(seed).split("\nfun f(")[1]
            tokens = function.replace("{", " { ").replace("}", " } ").split()
            # 每个打开的块是否在循环内；`while`/`for` 之后的下一个块是循环体。
            stack, pending = [False], False
            for token in tokens:
                if token in ("while", "for"):
                    pending = True
                elif token == "{":
                    stack.append(stack[-1] or pending)
                    pending = False
                elif token == "}":
                    stack.pop()
                elif token == "borrow":
                    if stack[-1]:
                        looped += 1
                    else:
                        plain += 1
        self.assertGreater(plain, 3 * looped)
        self.assertGreater(looped, 0)

    def test_program_has_the_prelude_and_one_function_under_test(self):
        source = fuzz.program(3)
        self.assertTrue(source.startswith(fuzz.PRELUDE))
        self.assertEqual(source.count("\nfun f("), 1)


class FuzzTest(unittest.TestCase):
    def test_divergence_and_crash_fail_and_keep_their_sources(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            keep = root / "kept"
            stats, reasons, failures = fuzz.fuzz(fake_cli(root), range(0, 7), 2, keep)
            failed = ["s1.ko", "s2.ko", "s3.ko", "s4.ko"]
            self.assertEqual(sorted(f.split(":")[0] for f in failures), failed)
            self.assertEqual(sorted(p.name for p in keep.iterdir()), failed)
            self.assertEqual((keep / "s1.ko").read_text(), fuzz.program(1))
        self.assertIn("exit 7", next(f for f in failures if f.startswith("s3.ko")))
        # s6 的被测函数前端不支持（SPEC-1018）：计数，但不算对照到。
        self.assertEqual(
            (stats["programs"], stats["compared_f"], stats["out_of_scope"],
             stats["frontend_unsupported"]),
            (7, 1, 2, 1))
        self.assertEqual(reasons, {"general: lambda": 1, "general: loop": 1})

    def test_nothing_compared_for_the_function_under_test_fails(self):
        # 前置函数照常一致而 `f` 全部范围外时，整体必须失败。
        with tempfile.TemporaryDirectory() as temporary:
            stats, _, failures = fuzz.fuzz(fake_cli(Path(temporary)), [5], 1, None)
        self.assertEqual(failures, [])
        self.assertEqual(stats["agree"], 1)
        self.assertEqual(len(fuzz.verdict(stats, failures)), 1)


if __name__ == "__main__":
    unittest.main()
