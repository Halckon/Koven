"""Check the test-only raw Unit census scope catalogue against the semantic oracle."""
from __future__ import annotations

from pathlib import Path
from typing import Any


def check_ordinary_census_catalog(corpus: Path, expectations: dict[str, Any]) -> None:
    """The TSV projects existing expectations; its scope column is NOT a language oracle.

    A source change, added case, or changed semantic expectation requires a fresh
    review of the raw/canonical/prepared scope rather than an automatic re-blessing.
    """
    expected = {
        f"probes/{name}.ko" if family == "probes" else f"programs/{name}/main.ko": spec
        for family in ("probes", "programs")
        for name, spec in expectations[family].items()
    }
    rows = (corpus / "ordinary-unit-census.tsv").read_text(encoding="utf-8").splitlines()
    if not rows or rows[0] != "# relative\tkind\tsource_sha256\texpected_diagnostics\tscope\traw_observation":
        raise ValueError("invalid ordinary Unit census catalogue header")
    seen: set[str] = set()
    for line in rows[1:]:
        fields = line.split("\t")
        if len(fields) != 6:
            raise ValueError(f"malformed ordinary Unit census row: {line!r}")
        relative, kind, sha, diagnostics, scope, raw = fields
        if relative in seen or relative not in expected:
            raise ValueError(f"duplicate or unregistered ordinary Unit census case: {relative}")
        seen.add(relative)
        spec = expected[relative]
        expected_codes = spec.get("all_diagnostics", [spec["diagnostic"]] if "diagnostic" in spec else [])
        if (kind, sha, diagnostics) != (spec["kind"], spec["source_sha256"], ",".join(expected_codes) or "-"):
            raise ValueError(f"ordinary Unit census semantic/source identity drift: {relative}")
        # Scope-specific raw observations are explicit, never public conformance
        # passes. Only the raw contract may project a real semantic success.
        if scope == "raw":
            if kind in ("run_ok", "runtime_abort") and raw == "ssa-verified":
                continue
            if (
                kind == "compile_fail"
                and raw in {f"diagnostic:{stage}:{spec['diagnostic']}" for stage in ("parse", "names", "types", "ownership")}
            ):
                continue
        elif scope == "canonical":
            if kind == "run_ok" and raw in (
                "diagnostic:names:L0148", "diagnostic:names:L0080", "diagnostic:types:L0165"
            ):
                continue
            if (relative, kind, raw) in (
                ("probes/z05_neg_redeclare_result.ko", "compile_fail", "ssa-verified"),
                ("probes/z20_neg_discard_result.ko", "compile_fail", "diagnostic:names:L0080"),
            ):
                continue
        elif (
            scope == "prepared" and kind == "run_ok" and raw == "prepared-unavailable"
            and relative in ("probes/z43_when_resource_custody.ko", "programs/enum_resource_custody/main.ko")
        ):
            continue
        raise ValueError(f"unsupported ordinary Unit census scope/outcome for {relative}: {kind}, {scope}, {raw}")
    if seen != set(expected):
        raise ValueError(f"ordinary Unit census missing registered cases: {sorted(set(expected) - seen)}")
