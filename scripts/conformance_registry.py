#!/usr/bin/env python3
"""Z9 separation helpers: external known_unimplemented registry and baseline hydration."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any, Callable

from conformance_catalogs import (
    KNOWN_UNIMPLEMENTED_FILENAME,
    POST_BASELINE_PROBES,
    SCHEMA_EXPECTATIONS,
    SCHEMA_KNOWN_UNIMPLEMENTED,
    VALID_UNIMPLEMENTED_MARKERS,
)

Z9_FORBIDDEN_EXPECTATION_FIELDS = frozenset(
    {
        "diagnostic_symbol",
        "all_diagnostic_symbols",
        "allowed_markers",
        "roadmap_blockers",
        "target_stdout",
        "baseline_marker",
    }
)


def validate_z9_clean_expectations(data: dict[str, Any], path: Path) -> None:
    """Reject compiler-internal artifacts or inline known_unimplemented in v2 expectations.json."""
    for section in ("probes", "programs"):
        items = data.get(section, {})
        if not isinstance(items, dict):
            continue
        for name, spec in items.items():
            if not isinstance(spec, dict):
                continue
            if spec.get("kind") == "known_unimplemented":
                raise ValueError(
                    f"{path}: {section}.{name} must not embed kind='known_unimplemented' in v2 expectations; "
                    f"register it in {KNOWN_UNIMPLEMENTED_FILENAME}"
                )
            forbidden = sorted(Z9_FORBIDDEN_EXPECTATION_FIELDS.intersection(spec.keys()))
            if forbidden:
                raise ValueError(
                    f"{path}: {section}.{name} contains Z9-forbidden compiler-internal fields {forbidden}"
                )


def load_known_unimplemented_registry(path: Path) -> dict[str, Any]:
    """Load and validate the external known_unimplemented runtime registry JSON."""
    data = json.loads(path.read_text(encoding="utf-8"))
    if not isinstance(data, dict) or data.get("schema") != SCHEMA_KNOWN_UNIMPLEMENTED:
        raise ValueError(f"invalid known_unimplemented registry schema in {path}")
    for section in ("probes", "programs"):
        items = data.get(section)
        if not isinstance(items, dict):
            raise ValueError(f"{path}: {section} must be a JSON object")
        for name, entry in items.items():
            if not isinstance(entry, dict):
                raise ValueError(f"{path}: {section}.{name} must be a JSON object")
            allowed = entry.get("allowed_markers")
            if (
                not isinstance(allowed, list)
                or not allowed
                or len(allowed) != len(set(allowed))
                or not all(isinstance(m, str) and m in VALID_UNIMPLEMENTED_MARKERS for m in allowed)
            ):
                raise ValueError(
                    f"{path}: {section}.{name} has invalid allowed_markers {allowed!r}"
                )
            if "roadmap_blockers" in entry:
                blockers = entry["roadmap_blockers"]
                if (
                    not isinstance(blockers, list)
                    or not blockers
                    or not all(isinstance(b, str) and b.strip() for b in blockers)
                ):
                    raise ValueError(
                        f"{path}: {section}.{name} has invalid roadmap_blockers {blockers!r}"
                    )
            if "note" in entry and (not isinstance(entry["note"], str) or not entry["note"].strip()):
                raise ValueError(f"{path}: {section}.{name} has invalid note")
    return data


def overlay_known_unimplemented_registry(
    data: dict[str, Any], registry: dict[str, Any], registry_path: Path
) -> None:
    """Apply external known_unimplemented entries onto loaded target expectations in memory."""
    for section in ("probes", "programs"):
        items = data.get(section, {})
        for name, entry in registry.get(section, {}).items():
            if name not in items:
                raise ValueError(
                    f"{registry_path}: unknown entry {section}.{name} not present in expectations.json"
                )
            spec = items[name]
            if spec.get("kind") != "run_ok":
                raise ValueError(
                    f"{registry_path}: {section}.{name} must overlay a run_ok target expectation (got {spec.get('kind')!r})"
                )
            spec["kind"] = "known_unimplemented"
            if section == "probes":
                spec["target_stdout"] = spec.pop("stdout")
            spec["allowed_markers"] = list(entry["allowed_markers"])
            if "roadmap_blockers" in entry:
                spec["roadmap_blockers"] = list(entry["roadmap_blockers"])
            if "note" in entry:
                spec["runtime_note"] = entry["note"]


def hydrate_baseline_markers(
    data: dict[str, Any],
    base_dir: Path,
    parse_tsv_matrix_fn: Callable[[str], dict[str, tuple[str, str]]],
) -> None:
    """Populate historical baseline_marker in memory from baseline-aef3f4f8.tsv when omitted on disk."""
    baseline_path = base_dir / "baseline-aef3f4f8.tsv"
    if not baseline_path.is_file():
        return
    baseline_rows = parse_tsv_matrix_fn(baseline_path.read_text(encoding="utf-8"))
    for name, spec in data.get("probes", {}).items():
        if "baseline_marker" in spec:
            continue
        if name in baseline_rows:
            spec["baseline_marker"] = baseline_rows[name][0]
        elif name in POST_BASELINE_PROBES:
            spec["baseline_marker"] = "POST_BASELINE"


def split_z9_expectations(raw_derived: dict[str, Any]) -> tuple[dict[str, Any], dict[str, Any]]:
    """Split derived expectations into a Z9-clean v2 matrix and an external known_unimplemented registry."""
    clean_sections: dict[str, dict[str, Any]] = {"probes": {}, "programs": {}}
    reg_sections: dict[str, dict[str, Any]] = {"probes": {}, "programs": {}}

    for section in ("probes", "programs"):
        for name, raw_spec in raw_derived.get(section, {}).items():
            spec = dict(raw_spec)
            for key in ("diagnostic_symbol", "all_diagnostic_symbols", "baseline_marker"):
                spec.pop(key, None)

            if spec.get("kind") == "known_unimplemented":
                reg_entry: dict[str, Any] = {
                    "allowed_markers": list(spec.pop("allowed_markers")),
                }
                if "roadmap_blockers" in spec:
                    reg_entry["roadmap_blockers"] = list(spec.pop("roadmap_blockers"))
                note = spec.get("note") or spec.get("oracle_derivation")
                if isinstance(note, str) and note.strip():
                    reg_entry["note"] = note
                reg_sections[section][name] = reg_entry

                spec["kind"] = "run_ok"
                if section == "probes":
                    target_stdout = spec.pop("target_stdout", None)
                    if isinstance(target_stdout, str) and target_stdout:
                        spec["stdout"] = target_stdout
                    elif not isinstance(spec.get("stdout"), str) or not spec["stdout"]:
                        raise ValueError(
                            f"cannot convert known_unimplemented probes.{name} to v2 run_ok expectation: "
                            "missing non-empty target_stdout/stdout; record the target stdout before splitting"
                        )
            clean_sections[section][name] = spec

    clean_expectations = {
        "schema": SCHEMA_EXPECTATIONS,
        "probes": clean_sections["probes"],
        "programs": clean_sections["programs"],
    }
    runtime_registry = {
        "schema": SCHEMA_KNOWN_UNIMPLEMENTED,
        "probes": reg_sections["probes"],
        "programs": reg_sections["programs"],
    }
    return clean_expectations, runtime_registry
