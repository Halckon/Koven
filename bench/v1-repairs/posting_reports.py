"""Replay the selected Ledger reports once, with the previous passing stream digests pinned."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys

from ledger_delta import UPSTREAM, REPORT_REQUIRED, index_entry, replay


# SPEC-1493, before changing the terminal valuation. Pin all 164 prior successes.
PREVIOUS = "f88bfa69e695893392c29c9054392db1b027eb8e659584afe0fe5cfe9332dda9"
ADDED = {
    f"regress/{name}.test#{line}"
    for name, lines in (
        ("2321", (20, 25, 30)),
        ("3196", (39, 45, 56)),
        ("unrealized-excluded-reports", (89, 102, 111, 119, 127, 139, 201)),
        ("value-unround-merged-precision", (74,)),
    )
    for line in lines
} | {"baseline/dir-commodity-value.test#24"}


def validate(rows):
    previous = [index_entry(row) for key, row in rows.items()
                if row["result"] == "passed" and key not in ADDED]
    signature = sha256(json.dumps(previous, sort_keys=True, separators=(",", ":")).encode()).hexdigest()
    if signature != PREVIOUS:
        raise ValueError("prior passing report inventory or output changed")
    failed = sorted(k for k in REPORT_REQUIRED | ADDED if rows[k]["result"] != "passed")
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
    subprocess.run([sys.executable, "-B", programs/"ledger_records_upstream.py", work/"upstream/ledger",
                    work/"upstream/bin/ledger", folder/"ledger", output/"extra.json"], check=True, timeout=120)
    subprocess.run([sys.executable, "-B", programs/"ledger_record_checks.py", work/"upstream/bin/ledger",
                    folder/"ledger", output/"records.json"], check=True, timeout=180)
    subprocess.run([sys.executable, "-B", programs/"terminal_checks.py", work/"upstream/bin/ledger",
                    folder/"ledger", output/"terminal.json"], check=True, timeout=180)
    subprocess.run([sys.executable, "-B", programs/"posting_checks.py", work/"upstream/bin/ledger",
                    folder/"ledger", output/"posting-checks.json"], check=True, timeout=180)


if __name__ == "__main__":
    main(*(Path(arg).resolve() for arg in sys.argv[1:]))
