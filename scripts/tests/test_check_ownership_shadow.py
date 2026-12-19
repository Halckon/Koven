"""SPEC-0977：所有权影子对照门禁。全仓语料上前端与内核必须零分歧；门禁自身不能因报告缺失、
格式变化或进程崩溃而静默通过。"""
import os
from pathlib import Path
import stat
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import check_ownership_shadow as gate  # noqa: E402

AGREE = "ownership-shadow: functions=3 agree=2 divergences=0 out_of_scope=1 frontend_unsupported=0\n" \
    "ownership-shadow: a.ko:3:1 f out-of-scope general: lambda\n"
DIVERGE = "ownership-shadow: functions=2 agree=0 divergences=2 out_of_scope=0 frontend_unsupported=0\n" \
    "ownership-shadow: a.ko:1:1 f silent-loss frontend=a.ko:1:9\n" \
    "ownership-shadow: a.ko:2:1 g kernel-failed invalid input\n"
NOT_COMPARED = "ownership-shadow: not compared (no ordinary ownership check ran)\n"


class ParseTest(unittest.TestCase):
    def test_summary_and_out_of_scope_are_not_divergences(self):
        report = gate.parse(AGREE + "error[L0131]: unrelated diagnostic\n")
        self.assertEqual(
            (report.functions, report.agree, report.out_of_scope, report.divergences), (3, 2, 1, [])
        )

    def test_every_divergence_kind_is_listed(self):
        for kind in (
            "silent-loss",
            "kernel-stricter L0131",
            "span-differs",
            "code-differs",
            "conflict-differs",
            "kernel-failed",
        ):
            text = (
                "ownership-shadow: functions=1 agree=0 divergences=1 out_of_scope=0 frontend_unsupported=0\n"
                f"ownership-shadow: a.ko:1:1 f {kind} x\n"
            )
            self.assertEqual(len(gate.parse(text).divergences), 1, kind)

    def test_not_compared_and_missing_report_are_distinguished(self):
        self.assertTrue(gate.parse(NOT_COMPARED).not_compared)
        self.assertIsNone(gate.parse("error: lexer failed\n"))

    def test_summary_that_disagrees_with_its_lines_is_rejected(self):
        # 摘要计数与逐条行不一致说明报告格式变了，门禁必须失败而不是按 0 分歧通过。
        lying = DIVERGE.replace("divergences=2", "divergences=0")
        with self.assertRaises(ValueError):
            gate.parse(lying)
        with self.assertRaises(ValueError):
            gate.parse("ownership-shadow: functions=x\n")


# 假 CLI：只有 KOVEN_OWNERSHIP_SHADOW 恰为 1 时才输出源码里 REPORT: 之后的报告；源码含 CRASH 时模拟 panic。
FAKE_CLI = """#!/usr/bin/env python3
import os, sys, pathlib
source = pathlib.Path(sys.argv[2]).read_text()
if 'CRASH' in source:
    sys.stderr.write("thread 'main' panicked at x\\n")
    sys.exit(101)
if os.environ.get('KOVEN_OWNERSHIP_SHADOW') == '1' and 'REPORT:' in source:
    sys.stderr.write(source.split('REPORT:', 1)[1].replace('\\\\n', '\\n'))
sys.exit(7 if 'ODD' in source else 2 if 'ICE' in source else 1 if 'ERR' in source else 0)
"""


class CheckTest(unittest.TestCase):
    def run_gate(self, **files):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            cli = root / "kovenc"
            cli.write_text(FAKE_CLI)
            cli.chmod(cli.stat().st_mode | stat.S_IEXEC)
            for name, report in files.items():
                (root / f"{name}.ko").write_text("REPORT:" + report.replace("\n", "\\n"))
            names = sorted(f"{name}.ko" for name in files)
            return gate.check(cli, names, root, jobs=4)

    def test_agreement_passes_and_counts_totals(self):
        totals, failures = self.run_gate(a=AGREE, b=NOT_COMPARED, c="")
        self.assertEqual(failures, [])
        self.assertEqual((totals.files, totals.functions, totals.not_compared, totals.no_report), (3, 3, 1, 1))

    def test_divergence_fails_with_its_lines(self):
        _, failures = self.run_gate(a=AGREE, b=DIVERGE)
        self.assertEqual(len(failures), 2)
        self.assertTrue(all("b.ko" in failure for failure in failures))

    def test_crash_fails(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            cli = root / "kovenc"
            cli.write_text(FAKE_CLI)
            cli.chmod(cli.stat().st_mode | stat.S_IEXEC)
            (root / "a.ko").write_text("CRASH")
            (root / "b.ko").write_text("REPORT:" + AGREE.replace("\n", "\\n"))
            _, failures = gate.check(cli, ["a.ko", "b.ko"], root)
        self.assertEqual(len(failures), 1)
        self.assertIn("a.ko", failures[0])

    def test_internal_error_without_completed_comparison_fails(self):
        # 退出码 2 是内部或操作错误：未完成对照时可能掩盖所有权阶段的 ICE，门禁必须失败；
        # 已完成对照的退出码 2（对照之后的阶段失败）只要零分歧就不失败。
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            cli = root / "kovenc"
            cli.write_text(FAKE_CLI)
            cli.chmod(cli.stat().st_mode | stat.S_IEXEC)
            (root / "a.ko").write_text("ICE")
            (root / "b.ko").write_text("ICE REPORT:" + NOT_COMPARED.replace("\n", "\\n"))
            (root / "c.ko").write_text("ICE REPORT:" + AGREE.replace("\n", "\\n"))
            totals, failures = gate.check(cli, ["a.ko", "b.ko", "c.ko"], root, jobs=2)
        self.assertEqual([failure.split(":")[0] for failure in failures], ["a.ko", "b.ko"])
        self.assertEqual(totals.functions, 3)

    def test_unknown_exit_code_fails_even_with_a_report(self):
        # check 只约定 0、1、2；新增的退出码不能被当成正常结果静默计数。
        _, failures = self.run_gate(a=AGREE, b=AGREE)
        self.assertEqual(failures, [])
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            cli = root / "kovenc"
            cli.write_text(FAKE_CLI)
            cli.chmod(cli.stat().st_mode | stat.S_IEXEC)
            (root / "a.ko").write_text("ODD REPORT:" + AGREE.replace("\n", "\\n"))
            (root / "b.ko").write_text("REPORT:" + AGREE.replace("\n", "\\n"))
            _, failures = gate.check(cli, ["a.ko", "b.ko"], root)
        self.assertEqual(len(failures), 1)
        self.assertIn("exit 7", failures[0])

    def test_gate_that_compared_nothing_fails(self):
        # 开关失效或报告整体消失时每个文件都“无报告”，门禁不能因此通过。
        _, failures = self.run_gate(a="", b=NOT_COMPARED)
        self.assertEqual(len(failures), 1)
        self.assertIn("no function", failures[0])

    def test_switch_is_set_to_exactly_one(self):
        self.assertEqual(gate.shadow_environment({"KOVEN_OWNERSHIP_SHADOW": "0"})["KOVEN_OWNERSHIP_SHADOW"], "1")


class CorpusTest(unittest.TestCase):
    def test_corpus_excludes_standard_sources_and_is_sorted(self):
        files = gate.corpus(["b/x.ko", "crates/lang-std/koven/a.ko", "a/y.ko", "a/z.txt"])
        self.assertEqual(files, ["a/y.ko", "b/x.ko"])


if __name__ == "__main__":
    unittest.main()
