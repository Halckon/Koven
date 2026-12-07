#!/usr/bin/env python3
"""Build and axiom-verify all F6 Lean 4 model proof slices from formal/parser/f6_lean_manifest.json."""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

ALLOWED_AXIOMS = {"propext", "Quot.sound", "Classical.choice"}
REPO_ROOT = Path(__file__).resolve().parent.parent
MANIFEST_PATH = REPO_ROOT / "formal/parser/f6_lean_manifest.json"


def verify_slice(entry: dict) -> int:
    wd = REPO_ROOT / entry["working_directory"]
    mod = entry["module"]
    expected = set(entry["theorems"])

    subprocess.run(["lake", "build"], cwd=wd, check=True)
    subprocess.run(
        ["lake", "env", "lean", "-DwarningAsError=true", f"{mod}.lean"],
        cwd=wd,
        check=True,
    )

    stdin_lines = [f"import {mod}"] + [f"#print axioms {thm}" for thm in entry["theorems"]]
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
    for raw_line in axioms_out.splitlines():
        line = raw_line.strip()
        if not line:
            continue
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

    print(f"Verified {len(selected)} F6 Lean 4 slices ({total_thms} theorems) with zero disallowed axioms.")


if __name__ == "__main__":
    main()
