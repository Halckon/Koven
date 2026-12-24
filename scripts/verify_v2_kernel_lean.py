#!/usr/bin/env python3
"""Build and axiom-verify all v2 kernel design-time Lean 4 slices from formal/v2_kernel/v2_lean_manifest.json."""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

ALLOWED_AXIOMS = {"propext", "Quot.sound", "Classical.choice"}
REPO_ROOT = Path(__file__).resolve().parent.parent
MANIFEST_PATH = REPO_ROOT / "formal/v2_kernel/v2_lean_manifest.json"


def verify_slice(entry: dict) -> int:
    wd = REPO_ROOT / entry["working_directory"]
    mod = entry["module"]
    raw_theorems = entry.get("theorems")
    if not isinstance(raw_theorems, list) or not raw_theorems:
        sys.exit(f"error: slice {mod} has empty or missing theorems list")
    expected = set(raw_theorems)
    if len(expected) != len(raw_theorems):
        sys.exit(f"error: slice {mod} has duplicate theorem names in manifest")

    subprocess.run(["lake", "build"], cwd=wd, check=True)
    subprocess.run(
        ["lake", "env", "lean", "-DwarningAsError=true", f"{mod}.lean"],
        cwd=wd,
        check=True,
    )

    stdin_lines = [f"import {mod}"] + [f"#print axioms {thm}" for thm in raw_theorems]
    res = subprocess.run(
        ["lake", "env", "lean", "--stdin"],
        cwd=wd,
        input="\n".join(stdin_lines) + "\n",
        text=True,
        capture_output=True,
        check=True,
    )
    axioms_out = res.stdout

    seen: set[str] = set()
    # Lean wraps long `#print axioms` dependency lists across lines; join each entry back onto one line.
    entries: list[str] = []
    for raw_line in axioms_out.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        if entries and not line.startswith("'"):
            entries[-1] = f"{entries[-1]} {line}"
        else:
            entries.append(line)
    for line in entries:
        m_none = re.fullmatch(r"'([^']+)' does not depend on any axioms", line)
        if m_none:
            seen.add(m_none.group(1))
            continue
        m_deps = re.fullmatch(r"'([^']+)' depends on axioms: \[([^\]]*)\]", line)
        if m_deps:
            thm = m_deps.group(1)
            deps = {a.strip() for a in m_deps.group(2).split(",") if a.strip()}
            bad = deps - ALLOWED_AXIOMS
            if bad:
                sys.exit(f"error: theorem {thm} depends on disallowed axioms: {sorted(bad)}")
            seen.add(thm)
            continue
        sys.exit(f"error: unexpected #print axioms output line in {mod}: {line}")

    missing = expected - seen
    if missing:
        sys.exit(f"error: missing axiom reports in {mod} for: {sorted(missing)}")
    print(f"OK {mod}: all {len(expected)} theorems depend only on allowed core Lean axioms")
    return len(expected)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--filter",
        default="",
        help="Optional substring filter on working_directory or module name.",
    )
    args = parser.parse_args()

    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    if not isinstance(manifest, list) or not manifest:
        sys.exit("error: v2_lean_manifest.json must be a non-empty list")

    seen_dirs: set[str] = set()
    seen_mods: set[str] = set()
    for entry in manifest:
        wd_str = entry.get("working_directory", "")
        mod_str = entry.get("module", "")
        if not wd_str or wd_str in seen_dirs:
            sys.exit(f"error: missing or duplicate working_directory in manifest: {wd_str!r}")
        if not mod_str or mod_str in seen_mods:
            sys.exit(f"error: missing or duplicate module in manifest: {mod_str!r}")
        seen_dirs.add(wd_str)
        seen_mods.add(mod_str)

    if not args.filter:
        disk_dirs = {
            f"formal/v2_kernel/{p.name}"
            for p in (REPO_ROOT / "formal/v2_kernel").iterdir()
            if p.is_dir() and (p / "lakefile.lean").is_file()
        }
        missing_from_manifest = sorted(disk_dirs - seen_dirs)
        if missing_from_manifest:
            sys.exit(
                f"error: formal/v2_kernel Lean packages missing from manifest: {missing_from_manifest}"
            )

    selected = [
        e
        for e in manifest
        if not args.filter or args.filter in e["working_directory"] or args.filter in e["module"]
    ]
    if not selected:
        sys.exit(f"error: no slices matched filter {args.filter!r}")

    total_thms = 0
    for entry in selected:
        total_thms += verify_slice(entry)

    print(
        f"Verified {len(selected)} v2 kernel Lean 4 slices ({total_thms} theorems) with zero disallowed axioms."
    )


if __name__ == "__main__":
    main()
