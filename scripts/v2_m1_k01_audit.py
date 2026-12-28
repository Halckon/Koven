#!/usr/bin/env python3
"""Reproducible P0 M1 Window Attribution & Dual-Path Maintenance-Cost Auditor.

Non-normative audit tool for ADR-0050 K01 gate readiness. It reuses
`scripts.loan_kernel.ir0_attribution_sampler` for C1-C4 classification and adds:
1. Full-denominator vs shadow-only split for in-scope `fix(...)` commits;
2. Dual-path production `.rs` maintenance cost (commit counts, file touchpoints,
   and added+deleted line churn across legacy frontend, legacy SSA backend,
   kernel projection, and `lang-frontend-kernel`);
3. Deterministic Markdown / JSON output for M1 & K01 gate reviews.
"""
from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
import json
import re
import subprocess
import sys
from pathlib import Path
from typing import Dict, List, Optional, Sequence, Tuple

REPO_ROOT = Path(__file__).resolve().parent.parent
if str(REPO_ROOT) not in sys.path:
    sys.path.insert(0, str(REPO_ROOT))

from scripts.loan_kernel.kernel_differential import load_unique_json  # noqa: E402
from scripts.loan_kernel.ir0_attribution_sampler import (  # noqa: E402
    AttributionEntry,
    CommitRecord,
    classify_commit,
    is_in_ir0_scope,
)

LEGACY_FE_MARKERS = (
    "lang-frontend/src/ownership_checking/",
    "lang-frontend/ownership_checking/",
)
KERNEL_PROJ_MARKERS = (
    "ownership_checking/kernel_projection/",
)
KERNEL_CRATE_MARKERS = (
    "lang-frontend-kernel/src/",
)
LEGACY_BE_MARKERS = (
    "lang-codegen/src/ssa/",
    "lang-codegen/ssa/",
)


@dataclass(frozen=True)
class FileChurn:
    path: str
    added: int
    deleted: int

    @property
    def total(self) -> int:
        return self.added + self.deleted


@dataclass(frozen=True)
class NumstatCommit:
    sha: str
    subject: str
    files: Tuple[FileChurn, ...]

    def to_commit_record(self) -> CommitRecord:
        return CommitRecord(
            sha=self.sha,
            subject=self.subject,
            files=tuple(f.path for f in self.files),
        )


@dataclass(frozen=True)
class FixAuditRow:
    sha: str
    short_sha: str
    category: str
    subject: str
    shadow_only: bool
    legacy_fe_files: int
    legacy_be_files: int
    kernel_files: int
    legacy_churn: int
    kernel_churn: int


@dataclass(frozen=True)
class DualPathCostSummary:
    total_commits: int
    legacy_fe_commits: int
    legacy_be_commits: int
    dual_legacy_commits: int
    kernel_commits: int
    both_legacy_and_kernel_commits: int
    prod_churn: Dict[str, int]
    prod_file_touches: Dict[str, int]


@dataclass(frozen=True)
class AuditReport:
    rev_range: str
    threshold: float
    total_non_merge_commits: int
    in_scope_fix_commits: int
    shadow_only_fix_commits: int
    non_shadow_fix_commits: int
    full_counts: Dict[str, int]
    non_shadow_counts: Dict[str, int]
    full_solvable_ratio: float
    non_shadow_solvable_ratio: float
    m1_gate_status: str  # PROCEED_K01_REVIEW | HOLD_SHADOW_ONLY
    dual_path_cost: DualPathCostSummary
    fix_rows: Tuple[FixAuditRow, ...]


def is_test_rust_path(path: str) -> bool:
    low = path.lower()
    return (
        "/tests/" in low
        or "_tests/" in low
        or low.endswith("_tests.rs")
        or low.endswith("/tests.rs")
    )


def classify_prod_layer(path: str) -> Optional[str]:
    """Map a production `.rs` file path to one of the four tracked layers."""
    if not path.endswith(".rs") or is_test_rust_path(path):
        return None
    if any(m in path for m in KERNEL_PROJ_MARKERS):
        return "kernel_proj"
    if any(m in path for m in KERNEL_CRATE_MARKERS):
        return "kernel_crate"
    if any(m in path for m in LEGACY_FE_MARKERS):
        return "legacy_fe"
    if any(m in path for m in LEGACY_BE_MARKERS):
        return "legacy_be"
    return None


def parse_git_numstat_text(text: str) -> List[NumstatCommit]:
    """Parse `git log --no-merges --format='COMMIT %H %s' --numstat` output."""
    commits: List[NumstatCommit] = []
    cur_sha: Optional[str] = None
    cur_subject = ""
    cur_files: List[FileChurn] = []

    def flush() -> None:
        if cur_sha is not None:
            commits.append(NumstatCommit(cur_sha, cur_subject, tuple(cur_files)))

    for raw_line in text.splitlines():
        if not raw_line.strip():
            continue
        if raw_line.startswith("COMMIT "):
            flush()
            parts = raw_line.split(" ", 2)
            cur_sha = parts[1] if len(parts) > 1 else ""
            cur_subject = parts[2] if len(parts) > 2 else ""
            cur_files = []
            continue
        if "\t" not in raw_line:
            continue
        parts = raw_line.split("\t", 2)
        if len(parts) != 3:
            continue
        added_s, deleted_s, path = parts
        added = int(added_s) if added_s.isdigit() else 0
        deleted = int(deleted_s) if deleted_s.isdigit() else 0
        cur_files.append(FileChurn(path=path.strip(), added=added, deleted=deleted))

    flush()
    return commits


def audit_commits(
    commits: Sequence[NumstatCommit],
    rev_range: str = "<synthetic>",
    threshold: float = 0.5,
) -> AuditReport:
    """Compute M1 attribution and dual-path maintenance cost metrics."""
    full_counts = {"C1": 0, "C2": 0, "C3": 0, "C4": 0}
    non_shadow_counts = {"C1": 0, "C2": 0, "C3": 0, "C4": 0}
    fix_rows: List[FixAuditRow] = []

    legacy_fe_commits = 0
    legacy_be_commits = 0
    dual_legacy_commits = 0
    kernel_commits = 0
    both_legacy_and_kernel = 0
    prod_churn = {"legacy_fe": 0, "legacy_be": 0, "kernel_proj": 0, "kernel_crate": 0}
    prod_touches = {"legacy_fe": 0, "legacy_be": 0, "kernel_proj": 0, "kernel_crate": 0}

    for commit in commits:
        layer_files = {"legacy_fe": 0, "legacy_be": 0, "kernel_proj": 0, "kernel_crate": 0}
        layer_churn = {"legacy_fe": 0, "legacy_be": 0, "kernel_proj": 0, "kernel_crate": 0}

        for fc in commit.files:
            layer = classify_prod_layer(fc.path)
            if layer is None:
                continue
            layer_files[layer] += 1
            layer_churn[layer] += fc.total
            prod_touches[layer] += 1
            prod_churn[layer] += fc.total

        has_lfe = layer_files["legacy_fe"] > 0
        has_lbe = layer_files["legacy_be"] > 0
        has_k = (layer_files["kernel_proj"] + layer_files["kernel_crate"]) > 0

        if has_lfe:
            legacy_fe_commits += 1
        if has_lbe:
            legacy_be_commits += 1
        if has_lfe and has_lbe:
            dual_legacy_commits += 1
        if has_k:
            kernel_commits += 1
        if (has_lfe or has_lbe) and has_k:
            both_legacy_and_kernel += 1

        rec = commit.to_commit_record()
        if not is_in_ir0_scope(rec):
            continue

        entry: AttributionEntry = classify_commit(rec)
        shadow_only = has_k and not has_lfe and not has_lbe
        full_counts[entry.category] += 1
        if not shadow_only:
            non_shadow_counts[entry.category] += 1

        fix_rows.append(
            FixAuditRow(
                sha=commit.sha,
                short_sha=commit.sha[:9],
                category=entry.category,
                subject=commit.subject,
                shadow_only=shadow_only,
                legacy_fe_files=layer_files["legacy_fe"],
                legacy_be_files=layer_files["legacy_be"],
                kernel_files=layer_files["kernel_proj"] + layer_files["kernel_crate"],
                legacy_churn=layer_churn["legacy_fe"] + layer_churn["legacy_be"],
                kernel_churn=layer_churn["kernel_proj"] + layer_churn["kernel_crate"],
            )
        )

    in_scope_total = len(fix_rows)
    shadow_only_total = sum(1 for r in fix_rows if r.shadow_only)
    non_shadow_total = in_scope_total - shadow_only_total

    full_solvable = full_counts["C1"] + full_counts["C2"] + full_counts["C3"]
    non_shadow_solvable = (
        non_shadow_counts["C1"] + non_shadow_counts["C2"] + non_shadow_counts["C3"]
    )
    full_ratio = (full_solvable / in_scope_total) if in_scope_total > 0 else 0.0
    non_shadow_ratio = (
        (non_shadow_solvable / non_shadow_total) if non_shadow_total > 0 else 0.0
    )

    gate_status = (
        "PROCEED_K01_REVIEW"
        if (in_scope_total > 0 and full_ratio >= threshold)
        else "HOLD_SHADOW_ONLY"
    )

    return AuditReport(
        rev_range=rev_range,
        threshold=threshold,
        total_non_merge_commits=len(commits),
        in_scope_fix_commits=in_scope_total,
        shadow_only_fix_commits=shadow_only_total,
        non_shadow_fix_commits=non_shadow_total,
        full_counts=full_counts,
        non_shadow_counts=non_shadow_counts,
        full_solvable_ratio=full_ratio,
        non_shadow_solvable_ratio=non_shadow_ratio,
        m1_gate_status=gate_status,
        dual_path_cost=DualPathCostSummary(
            total_commits=len(commits),
            legacy_fe_commits=legacy_fe_commits,
            legacy_be_commits=legacy_be_commits,
            dual_legacy_commits=dual_legacy_commits,
            kernel_commits=kernel_commits,
            both_legacy_and_kernel_commits=both_legacy_and_kernel,
            prod_churn=prod_churn,
            prod_file_touches=prod_touches,
        ),
        fix_rows=tuple(fix_rows),
    )


def review_k02(report: AuditReport, ledger: dict) -> dict:
    """Reconcile human attribution with the full fix population, including exclusions."""
    if not isinstance(ledger, dict) or set(ledger) != {"range", "fixes", "overhead_minutes"}:
        raise ValueError("expected range, fixes and overhead_minutes")
    if ledger["range"] != report.rev_range:
        raise ValueError("review belongs to a different window")
    if not isinstance(ledger["fixes"], list):
        raise ValueError("expected a list of reviewed fixes")

    def minutes(value):
        if value is not None and (type(value) is not int or value < 0):
            raise ValueError("cost must be non-negative whole minutes or null")
        return value

    remaining = {row.sha: row for row in report.fix_rows}
    overhead = minutes(ledger["overhead_minutes"])
    matched = measured = delta = 0
    for item in ledger["fixes"]:
        if not isinstance(item, dict) or not isinstance(item.get("sha"), str):
            raise ValueError("expected a full fix SHA")
        row = remaining.pop(item["sha"], None)
        if row is None:
            raise ValueError("repeated fix or fix outside the audited window")
        if not isinstance(item.get("reason"), str) or not item["reason"].strip():
            raise ValueError(f"missing review basis for {row.sha}")
        fields = {"sha", "scope", "reason"}
        if item.get("scope") == "excluded" and set(item) == fields:
            continue
        if (item.get("scope") != "matched" or not row.legacy_fe_files
                or set(item) != fields | {"legacy_minutes", "candidate_minutes"}):
            raise ValueError(f"invalid K02 comparison for {row.sha}")
        matched += 1
        old = minutes(item["legacy_minutes"])
        new = minutes(item["candidate_minutes"])
        if old is not None and new is not None:
            measured += 1
            delta += old - new
    if remaining:
        raise ValueError("unreviewed fixes: " + ", ".join(sorted(remaining)))

    net = None
    if not matched:
        status = "NO_MATCHED_REPAIRS"
    elif measured < matched or overhead is None:
        status = "MISSING_COSTS"
    else:
        net = delta - overhead
        status = "POSITIVE_DELTA" if net > 0 else "NO_NET_SAVING"
    return {"matched": matched, "measured": measured, "net_minutes": net, "status": status}


# The replay test passes when it detects the known missing cleanup. Its exit
# status alone says nothing about readiness.
K02_TEST = "equivalence::all_required_rows_keep_the_original_unit_gap_visible"


def replay_k02() -> dict:
    output = subprocess.check_output([
        "cargo", "test", "--offline", "--locked", "--manifest-path",
        "scripts/loan_kernel/phase2_replay/Cargo.toml", "--test", "k02_eligibility",
        K02_TEST, "--", "--exact", "--show-output",
    ], cwd=REPO_ROOT, text=True)
    lines = [line for line in output.splitlines() if line.startswith("K02_REPLAY")]
    if len(lines) != 1:
        raise ValueError("expected exactly one K02 replay receipt")
    match = re.fullmatch(
        r"K02_REPLAY required=([0-9]+) excluded=([0-9]+) cleanup=([0-9]+) rejected=([0-9]+) "
        r"missing=([^ ]+) admitted=(true|false)", lines[0])
    if not match:
        raise ValueError("invalid K02 replay format")

    required, excluded, cleanup, rejected = map(int, match.groups()[:4])
    missing = [] if match[5] == "-" else match[5].split(",")
    admitted = match[6] == "true"
    # SPEC-1410 fixes the denominator even if a row lacks published facts.
    if ((required, excluded, rejected) != (7, 5, 2)
            or cleanup + rejected + len(missing) != required
            # Only take is accepted inside the fixed rejected unit. An excluded
            # or rejected function cannot stand in for that cleanup obligation.
            or missing not in ([], ["k02_cases/rejected.ko#take"])
            or (admitted and missing)):
        raise ValueError("inconsistent K02 replay evidence")
    return {"required": required, "excluded": excluded, "cleanup": cleanup, "rejected": rejected,
            "missing": missing, "admitted": admitted}


def preflight_k02(report: AuditReport, review: dict) -> dict:
    replay = replay_k02()
    reasons = []
    if report.m1_gate_status != "PROCEED_K01_REVIEW":
        reasons.append(report.m1_gate_status)
    if review["status"] != "POSITIVE_DELTA":
        reasons.append(review["status"])
    if not replay["admitted"]:
        reasons.append("MISSING_UNIT_DROPS" if replay["missing"] else "REPLAY_NOT_ADMITTED")
    return {"status": "HOLD" if reasons else "MANUAL_REVIEW", "production_authorized": False,
            "reasons": reasons, "replay": replay}


def preflight_markdown(check: dict) -> str:
    rows = check["replay"]
    summary = [
        f"### K02 preflight — {check['status']}",
        "This result does not authorize production takeover or change ADR-0048.",
        f"Current checkout replay — {rows['required']} required, {rows['excluded']} excluded, "
        f"{rows['cleanup']} cleanup checks, {rows['rejected']} rejected functions verified.",
    ]
    if check["reasons"]:
        summary.append("Blocking evidence — " + ", ".join(check["reasons"]))
    if rows["missing"]:
        summary.append("Missing UnitDrops — " + ", ".join(f"`{item}`" for item in rows["missing"]))
    return "\n\n".join(summary)


def format_markdown(report: AuditReport) -> str:
    dp = report.dual_path_cost
    lines = [
        f"### M1 Window Attribution (`{report.rev_range}`)",
        "",
        "| Metric | Value |",
        "| --- | --- |",
        f"| Non-merge commits in window | {report.total_non_merge_commits} |",
        f"| In-scope `fix(...)` commits (full denominator) | {report.in_scope_fix_commits} |",
        f"| Shadow-only `fix(...)` commits | {report.shadow_only_fix_commits} |",
        f"| Non-shadow `fix(...)` commits | {report.non_shadow_fix_commits} |",
        (
            f"| Full C1/C2/C3/C4 | "
            f"C1={report.full_counts['C1']}, C2={report.full_counts['C2']}, "
            f"C3={report.full_counts['C3']}, C4={report.full_counts['C4']} |"
        ),
        (
            f"| Full `(C1+C2+C3)/total` | "
            f"{report.full_solvable_ratio * 100:.1f}% (threshold {report.threshold * 100:.0f}%) |"
        ),
        (
            f"| Non-shadow `(C1+C2+C3)/non_shadow` | "
            f"{report.non_shadow_solvable_ratio * 100:.1f}% |"
        ),
        f"| M1 Auto-Screen Gate Status | `{report.m1_gate_status}` |",
        "",
        "### Dual-Path Production `.rs` Maintenance Cost",
        "",
        "| Layer | Commits | Prod File Touches | Added+Deleted Lines |",
        "| --- | --- | --- | --- |",
        (
            f"| Legacy Frontend (`ownership_checking`, excl. `kernel_projection`) | "
            f"{dp.legacy_fe_commits} | {dp.prod_file_touches['legacy_fe']} | "
            f"{dp.prod_churn['legacy_fe']} |"
        ),
        (
            f"| Legacy SSA Backend (`lang-codegen/src/ssa`) | "
            f"{dp.legacy_be_commits} | {dp.prod_file_touches['legacy_be']} | "
            f"{dp.prod_churn['legacy_be']} |"
        ),
        (
            f"| Dual-Legacy (`legacy_fe` + `legacy_be` in same commit) | "
            f"{dp.dual_legacy_commits} | - | - |"
        ),
        (
            f"| Kernel Projection (`ownership_checking/kernel_projection`) | "
            f"- | {dp.prod_file_touches['kernel_proj']} | {dp.prod_churn['kernel_proj']} |"
        ),
        (
            f"| Kernel Crate (`lang-frontend-kernel/src`) | "
            f"- | {dp.prod_file_touches['kernel_crate']} | {dp.prod_churn['kernel_crate']} |"
        ),
        (
            f"| Any Kernel/Shadow (`kernel_proj` or `kernel_crate`) | "
            f"{dp.kernel_commits} | "
            f"{dp.prod_file_touches['kernel_proj'] + dp.prod_file_touches['kernel_crate']} | "
            f"{dp.prod_churn['kernel_proj'] + dp.prod_churn['kernel_crate']} |"
        ),
        (
            f"| Both Legacy & Kernel in same commit | "
            f"{dp.both_legacy_and_kernel_commits} | - | - |"
        ),
    ]
    return "\n".join(lines)


def run_git_numstat(rev_range: str, repo_root: Path = REPO_ROOT) -> str:
    return subprocess.check_output(
        [
            "git",
            "log",
            "--no-merges",
            "--format=COMMIT %H %s",
            "--numstat",
            rev_range,
        ],
        cwd=str(repo_root),
        text=True,
    )


def main(argv: Optional[Sequence[str]] = None) -> int:
    parser = argparse.ArgumentParser(
        description="Audit M1 attribution and dual-path maintenance cost for ADR-0050 K01 readiness."
    )
    parser.add_argument(
        "--range",
        dest="rev_range",
        default="c073a0695..HEAD",
        help="Git revision range to audit (default: c073a0695..HEAD).",
    )
    parser.add_argument(
        "--threshold",
        type=float,
        default=0.5,
        help="Stop-loss threshold for (C1+C2+C3)/total (default: 0.5).",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Emit full structured report as JSON.",
    )
    parser.add_argument(
        "--markdown",
        action="store_true",
        help="Emit Markdown summary tables (default if --json is not set).",
    )
    parser.add_argument(
        "--k02-review", type=Path,
        help="Reconcile this window with an explicit, per-fix K02 cost review.",
    )
    parser.add_argument(
        "--k02-preflight", action="store_true",
        help="With --k02-review, run only the offline K02 manifest replay. Exit 1 on hold, 2 on invalid evidence.",
    )
    args = parser.parse_args(argv)
    if args.k02_preflight:
        if not args.k02_review:
            parser.error("--k02-preflight requires --k02-review")
        if not 0 <= args.threshold <= 1:
            parser.error("--threshold must be between 0 and 1")

    if args.k02_review:
        # Two ranges can have the same fixes but different rollout costs.
        endpoints = args.rev_range.split("..")
        if len(endpoints) != 2 or not all(endpoints) or "..." in args.rev_range:
            parser.error("expected base..head for a K02 review")
        try:
            base, head = (
                subprocess.check_output(
                    ["git", "rev-parse", "--verify", "--end-of-options", rev + "^{commit}"],
                    cwd=REPO_ROOT, text=True,
                ).strip()
                for rev in endpoints
            )
        except (OSError, subprocess.CalledProcessError):
            parser.error("cannot resolve the K02 window")
        # A..B also accepts unrelated histories and backwards ranges. Neither
        # measures the effort between two successive states of the project.
        try:
            subprocess.check_output(["git", "merge-base", "--is-ancestor", base, head], cwd=REPO_ROOT)
        except OSError as exc:
            parser.error(f"cannot verify the K02 window history: {exc}")
        except subprocess.CalledProcessError as exc:
            if exc.returncode != 1:
                parser.error("cannot verify the K02 window history")
            parser.error("K02 base must be a strict ancestor of head")
        if base == head:
            parser.error("K02 base must be a strict ancestor of head")
        args.rev_range = f"{base}..{head}"
    try:
        raw = run_git_numstat(args.rev_range, REPO_ROOT)
    except (OSError, UnicodeError, subprocess.CalledProcessError) as exc:
        parser.error(f"cannot read audit window history: {exc}")
    commits = parse_git_numstat_text(raw)
    report = audit_commits(commits, rev_range=args.rev_range, threshold=args.threshold)

    review = preflight = None
    if args.k02_review:
        try:
            ledger = load_unique_json(args.k02_review.read_bytes())
            review = review_k02(report, ledger)
        except (OSError, ValueError) as exc:
            parser.error(str(exc))

        if args.k02_preflight:
            try:
                preflight = preflight_k02(report, review)
            except (OSError, ValueError, subprocess.CalledProcessError) as exc:
                parser.error(f"K02 replay failed: {exc}")

    if args.json:
        result = asdict(report)
        if preflight:
            result["k02_preflight"] = preflight
        if review:
            result["k02_review"] = review
        print(json.dumps(result, ensure_ascii=False, indent=2))
    else:
        print(format_markdown(report))
        if review:
            net = review["net_minutes"]
            print("\n### K02 reviewed repair costs\n")
            print(f"Matched {review['matched']}/{report.in_scope_fix_commits}, "
                  f"measured pairs {review['measured']}, "
                  f"net minutes {net if net is not None else 'unknown'} "
                  f"(`{review['status']}`).")
        if preflight:
            print()
            print(preflight_markdown(preflight))
    return 1 if preflight and preflight["status"] == "HOLD" else 0


if __name__ == "__main__":
    raise SystemExit(main())
