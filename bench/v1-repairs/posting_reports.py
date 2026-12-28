"""Replay the selected Ledger reports once, with the previous passing stream digests pinned."""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys

from ledger_delta import UPSTREAM, REPORT_REQUIRED, index_entry, replay


# Lock the previous two-host inventory. New matches are separate.
PREVIOUS = "d486a791439e31e2adb994c3f9ce953c34251ea198e851618cfccbece4482562"
ADDED = {
    "baseline/opt-exchange.test#103",
    "baseline/opt-exchange.test#136",
    "regress/3FE26304.test#74",
    "regress/cov9-history-map-prices.test#20",
    "regress/coverage-wave7-history-edge.test#33",
    "regress/unrealized-footing-two-lots.test#76",
    "regress/unrealized-lot-price-fallback.test#39",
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
    for name in ("revaluation", "exchange"):
        subprocess.run([sys.executable, "-B", programs/(name+"_checks.py"), work/"upstream/ledger",
                        work/"upstream/bin/ledger", folder/"ledger", output/(name+".json")], check=True, timeout=180)
    for name in ("fx", "settlement"):
        path = output/(name+".json")
        subprocess.run([sys.executable, "-B", programs/(name+"_checks.py"), folder/"ledger", path],
                       cwd=work, check=True, timeout=180)
        rows = json.loads(path.read_bytes())
        size = 849 if name == "fx" else 69
        if len(rows) != size or not all(row["match"] for row in rows):
            raise ValueError(("incomplete or divergent Ledger supplement", name))
    for name in ("fixed", "price_precision", "round"):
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
