"""Unit tests for scripts/v2_m1_k01_audit.py."""
from __future__ import annotations

import unittest

from scripts.v2_m1_k01_audit import (
    audit_commits,
    classify_prod_layer,
    format_markdown,
    parse_git_numstat_text,
)

SAMPLE_NUMSTAT = """\
COMMIT 1111111111111111111111111111111111111111 fix(refine): align drop_planner and ssa refine exit cleanup
12\t4\tcrates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/drop_planner.rs
30\t10\tcrates/lang-codegen/src/ssa/refine/build.rs
15\t0\tcrates/lang-codegen/src/ssa/refine_subset_tests/exit_cleanup.rs

COMMIT 2222222222222222222222222222222222222222 fix(frontend): map kernel shadow diagnostic code
5\t2\tcrates/lang-frontend/src/ownership_checking/kernel_projection/shadow.rs
10\t1\tcrates/lang-frontend-kernel/src/ownership.rs
8\t0\tcrates/lang-frontend-kernel/src/ownership/tests.rs

COMMIT 3333333333333333333333333333333333333333 fix(refine): route elvis short-circuit in subset
20\t5\tcrates/lang-codegen/src/ssa/refine/subset/scalar_text/control.rs

COMMIT 4444444444444444444444444444444444444444 feat(v2): expand kernel projection coverage
40\t10\tcrates/lang-frontend/src/ownership_checking/kernel_projection/expr.rs
-\t-\tdocs/assets/diagram.png

COMMIT 5555555555555555555555555555555555555555 fix(docs): typo in readme
1\t1\tREADME.md
"""


class V2M1K01AuditTests(unittest.TestCase):
    def test_classify_prod_layer_excludes_tests_and_separates_projection(self) -> None:
        self.assertEqual(
            classify_prod_layer(
                "crates/lang-frontend/src/ownership_checking/kernel_projection/shadow.rs"
            ),
            "kernel_proj",
        )
        self.assertEqual(
            classify_prod_layer("crates/lang-frontend-kernel/src/cleanup.rs"),
            "kernel_crate",
        )
        self.assertEqual(
            classify_prod_layer(
                "crates/lang-frontend/src/ownership_checking/compilation_unit/dataflow/liveness.rs"
            ),
            "legacy_fe",
        )
        self.assertEqual(
            classify_prod_layer("crates/lang-codegen/src/ssa/refine/build.rs"),
            "legacy_be",
        )
        self.assertIsNone(
            classify_prod_layer("crates/lang-frontend-kernel/src/ownership/tests.rs")
        )
        self.assertIsNone(
            classify_prod_layer(
                "crates/lang-codegen/src/ssa/refine_subset_tests/routing.rs"
            )
        )
        self.assertIsNone(classify_prod_layer("docs/proposals/v2-kernel-roadmap.md"))

    def test_parse_and_audit_metrics(self) -> None:
        commits = parse_git_numstat_text(SAMPLE_NUMSTAT)
        self.assertEqual(len(commits), 5)

        report = audit_commits(commits, rev_range="base..head", threshold=0.5)
        self.assertEqual(report.total_non_merge_commits, 5)
        self.assertEqual(report.in_scope_fix_commits, 3)
        self.assertEqual(report.shadow_only_fix_commits, 1)
        self.assertEqual(report.non_shadow_fix_commits, 2)

        # Full denominator: C1=1 (commit 1), C3=1 (commit 3), C4=1 (commit 2 shadow-only)
        self.assertEqual(report.full_counts, {"C1": 1, "C2": 0, "C3": 1, "C4": 1})
        self.assertAlmostEqual(report.full_solvable_ratio, 2.0 / 3.0)
        self.assertEqual(report.non_shadow_counts, {"C1": 1, "C2": 0, "C3": 1, "C4": 0})
        self.assertAlmostEqual(report.non_shadow_solvable_ratio, 1.0)
        self.assertEqual(report.m1_gate_status, "PROCEED_K01_REVIEW")

        dp = report.dual_path_cost
        self.assertEqual(dp.legacy_fe_commits, 1)
        self.assertEqual(dp.legacy_be_commits, 2)
        self.assertEqual(dp.dual_legacy_commits, 1)
        self.assertEqual(dp.kernel_commits, 2)
        self.assertEqual(dp.both_legacy_and_kernel_commits, 0)
        self.assertEqual(
            dp.prod_churn,
            {
                "legacy_fe": 16,
                "legacy_be": 65,
                "kernel_proj": 57,
                "kernel_crate": 11,
            },
        )
        self.assertEqual(
            dp.prod_file_touches,
            {
                "legacy_fe": 1,
                "legacy_be": 2,
                "kernel_proj": 2,
                "kernel_crate": 1,
            },
        )

    def test_hold_shadow_only_when_below_threshold(self) -> None:
        commits = parse_git_numstat_text(SAMPLE_NUMSTAT)
        report = audit_commits(commits, rev_range="base..head", threshold=0.8)
        self.assertEqual(report.m1_gate_status, "HOLD_SHADOW_ONLY")

    def test_markdown_format_contains_key_sections(self) -> None:
        commits = parse_git_numstat_text(SAMPLE_NUMSTAT)
        report = audit_commits(commits, rev_range="base..head", threshold=0.5)
        md = format_markdown(report)
        self.assertIn("M1 Window Attribution (`base..head`)", md)
        self.assertIn("`PROCEED_K01_REVIEW`", md)
        self.assertIn("Dual-Path Production `.rs` Maintenance Cost", md)


if __name__ == "__main__":
    unittest.main()
