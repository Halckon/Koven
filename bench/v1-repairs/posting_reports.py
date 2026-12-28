"""Replay the selected Ledger reports once, with the previous passing stream digests pinned."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys

from ledger_delta import UPSTREAM, REPORT_REQUIRED, index_entry, replay


# Lock the previous two-host inventory. New matches are separate.
PREVIOUS = "1e9d550a764aaed4ce16ec77caecac424ce0394c4e7ed6297b44b77648900e40"
ADDED = {
    "baseline/opt-no-rounding.test#81",
    "regress/14DB77E7.test#18",
    "regress/9E0E606D.test#19",
    "regress/A560FDAD.test#85",
    "regress/BFD3FBE1.test#16",
    "regress/cov4-directive-apply-fixed.test#15",
    "regress/coverage-history-revalued.test#22",
    "regress/unrealized-excluded-reports.test#72",
    "regress/unrealized-excluded-reports.test#76",
    "regress/unrealized-excluded-reports.test#214",
}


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
    for name in ("fixed", "price_precision"):
        subprocess.run([sys.executable, "-B", programs/(name+"_checks.py"), work/"upstream/bin/ledger",
                        folder/"ledger", output/(name+".json")], check=True, timeout=120)
    subprocess.run([sys.executable, "-B", programs/"ledger_record_checks.py", work/"upstream/bin/ledger",
                    folder/"ledger", output/"records.json"], check=True, timeout=180)
    subprocess.run([sys.executable, "-B", programs/"terminal_checks.py", work/"upstream/bin/ledger",
                    folder/"ledger", output/"terminal.json"], check=True, timeout=180)
    subprocess.run([sys.executable, "-B", programs/"period_checks.py", work/"upstream",
                    folder/"ledger", output/"period.json"], check=True, timeout=180)
    subprocess.run([sys.executable, "-B", programs/"posting_checks.py", work/"upstream/bin/ledger",
                    folder/"ledger", output/"posting-checks.json"], check=True, timeout=180)


if __name__ == "__main__":
    main(*(Path(arg).resolve() for arg in sys.argv[1:]))
