"""Replay the selected Ledger reports once, with the previous passing stream digests pinned."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys

from ledger_delta import UPSTREAM, REPORT_REQUIRED, index_entry, replay


# SPEC-1449, native Linux 52136909685. Compare every prior pass, not just a count.
PREVIOUS = "2d6d04a2242eca484106a6ea56cec1f36f061017703b2606c5c33c0f5ef54aae"
ADDED = {f"regress/unrealized-excluded-reports.test#{n}" for n in (151, 163, 194)}


def validate(rows):
    previous = [index_entry(row) for key, row in rows.items()
                if row["result"] == "passed" and key not in ADDED]
    signature = sha256(json.dumps(previous, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
    if signature != PREVIOUS:
        raise ValueError("prior passing report inventory or output changed")
    failed = sorted(k for k in REPORT_REQUIRED if rows[k]["result"] != "passed")
    if failed:
        raise ValueError(("targeted reports failed", failed))


def main(work, compiler, programs, output):
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=work/"upstream/ledger", text=True)
    if revision.strip() != UPSTREAM:
        raise ValueError("unexpected Ledger revision")
    output.mkdir()
    folder, rows, summary = replay("posting", work, compiler, programs, output, reports=True)
    validate(rows)
    print("Ledger reports", summary["results"])
    subprocess.run([sys.executable, "-B", programs/"posting_checks.py", work/"upstream/bin/ledger",
                    folder/"ledger", output/"posting-checks.json"], check=True, timeout=180)


if __name__ == "__main__":
    main(*(Path(arg).resolve() for arg in sys.argv[1:]))
