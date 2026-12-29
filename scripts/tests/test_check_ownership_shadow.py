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
                path = root / f"{name}.ko"
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("REPORT:" + report.replace("\n", "\\n"))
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
        # 对照完成后的下游错误仍须可见，不能让一致数被误读为 check 成功数。
        self.assertEqual(totals.exit_2_with_report, ["c.ko"])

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

    def test_all_scoped_out_is_not_a_successful_comparison(self):
        _, failures = self.run_gate(a=AGREE.replace("functions=3 agree=2", "functions=1 agree=0"))
        self.assertTrue(failures)

    def test_corpus_gate_rejects_falling_coverage_and_new_exclusions(self):
        totals, _ = self.run_gate(a=AGREE)
        self.assertEqual(len(gate.coverage_failures(totals)), 2)
        totals.agree = gate.MIN_AGREEMENTS
        # 任何新增范围外函数（KNOWN_EXCLUSIONS 已清空）与超出基线的前端不支持均必须失败。
        self.assertIn("a.ko", gate.coverage_failures(totals)[0])
        totals.exclusions = []
        self.assertEqual(gate.coverage_failures(totals), [])
        totals.frontend_unsupported = gate.KNOWN_FRONTEND_UNSUPPORTED
        self.assertEqual(gate.coverage_failures(totals), [])
        totals.frontend_unsupported = gate.KNOWN_FRONTEND_UNSUPPORTED + 1
        self.assertTrue(gate.coverage_failures(totals))

    def test_selected_closure_functions_cannot_be_excluded_again(self):
        totals, _ = self.run_gate(a=AGREE)
        totals.agree = gate.MIN_AGREEMENTS
        root = "scripts/loan_kernel/phase2_replay/tests/selected_capture/cb01_selected_capture_"
        totals.exclusions = [
            (f"{root}{suffix}.ko", name, "general: closure local used outside a call")
            for suffix, name in (("escape_rejected", "escape"), ("repeat", "probe"))
        ]
        failures = gate.coverage_failures(totals)
        self.assertEqual([row.split(":")[0] for row in failures],
                         [path for path, _, _ in totals.exclusions])
        self.assertGreaterEqual(gate.MIN_AGREEMENTS, 2361)

    def test_new_agreements_cannot_replace_a_file_that_lost_its_comparison(self):
        added = (f"ownership-shadow: functions={gate.MIN_AGREEMENTS} agree={gate.MIN_AGREEMENTS} "
                 "divergences=0 out_of_scope=0 frontend_unsupported=0\n")
        empty = "ownership-shadow: functions=0 agree=0 divergences=0 out_of_scope=0 frontend_unsupported=0\n"
        totals, errors = self.run_gate(added=added, missing="ERR", skipped=NOT_COMPARED, gone=empty)
        self.assertEqual(errors, [])
        self.assertEqual(totals.agree, gate.MIN_AGREEMENTS)
        failures = gate.coverage_failures(totals)
        self.assertEqual([failure.split(":")[0] for failure in failures], ["gone.ko", "missing.ko", "skipped.ko"])
        self.assertIn("no_report", failures[1])
        self.assertIn("not_compared", failures[2])

    def test_known_uncompared_files_do_not_exempt_neighbors_or_a_missing_report(self):
        root = "crates/lang-cli/tests/fixtures/single_file_analysis/"
        totals, _ = self.run_gate(**{
            root + "success": NOT_COMPARED,  # 常量单元可成功退出。
            root + "new": NOT_COMPARED,
            root + "typed": "ERR",
            "editors/textmate/tests/highlight": "ERR",
        })
        totals.agree = gate.MIN_AGREEMENTS
        failures = gate.coverage_failures(totals)
        self.assertEqual([failure.split(":")[0] for failure in failures],
                         [root + "new.ko", root + "typed.ko"])

    def test_only_diagnostic_backed_early_phase_failures_can_skip_comparison(self):
        prefix = "crates/lang-frontend/tests/fixtures/"
        paths = ["phase1/parser-file-fail/new", "phase2/type-fail/new", "phase3/ownership-fail/new"]
        totals, _ = self.run_gate(**{prefix + path: "ERR\n" + NOT_COMPARED for path in paths},
                                  **{prefix + "phase1/parser-file-fail/silent": NOT_COMPARED})
        totals.agree = gate.MIN_AGREEMENTS
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            self.assertEqual(len(gate.coverage_failures(totals, root)), 4)
            for path in paths + ["phase1/parser-file-fail/silent"]:
                sidecar = root / (prefix + path + ".diag")
                sidecar.parent.mkdir(parents=True, exist_ok=True)
                sidecar.write_text("L0047\t16\t19\n")
            failures = gate.coverage_failures(totals, root)
            self.assertEqual([failure.split(":")[0] for failure in failures],
                             [prefix + "phase1/parser-file-fail/silent.ko", prefix + paths[2] + ".ko"])

    def test_switch_is_set_to_exactly_one(self):
        self.assertEqual(gate.shadow_environment({"KOVEN_OWNERSHIP_SHADOW": "0"})["KOVEN_OWNERSHIP_SHADOW"], "1")


class CorpusTest(unittest.TestCase):
    def test_corpus_excludes_standard_sources_and_is_sorted(self):
        files = gate.corpus([
            "b/x.ko",
            "crates/lang-std/koven/a.ko",
            "bench/v1-repairs/probe.ko",
            "a/y.ko",
            "a/z.txt",
        ])
        self.assertEqual(files, ["a/y.ko", "b/x.ko"])


if __name__ == "__main__":
    unittest.main()
