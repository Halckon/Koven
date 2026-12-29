#!/usr/bin/env bash
# Use the executable and test driver emitted by one pinned Cargo build.
set -euo pipefail
: "${K:?}" "${P:?}" "${UP:?}" "${CARGO_LOG:?}" "${OUT:?}"
dir="$(cd "$(dirname "$0")" && pwd)"
mkdir -m 700 "$OUT"
cd "$OUT"
mkdir receipts
"$K" build --project "$P/text/project.toml" --entry csvtool.run -o xsv
"$K" build --project "$P/text/project.toml" --entry csvtool.timedFrequency -o timed
sha256sum xsv timed > receipts/executables.sha256
python3 -B "$dir/partition.py" xsv "$UP" "$CARGO_LOG" "$P/host_io.py" partition
cp partition/receipt.json receipts/partition.json
python3 -B "$dir/../rust_text.py" xsv-join partition/tests partition/reference xsv receipts/upstream.json
python3 -B "$dir/join.py" xsv partition/reference receipts/join.json
python3 -B "$dir/cli.py" xsv partition/reference receipts/cli.json
python3 -B "$dir/frequency_errors.py" xsv partition/reference timed receipts/index.json
python3 -B "$dir/frequency.py" xsv partition/reference receipts/frequency.json
python3 -B "$dir/flatten.py" xsv partition/reference receipts/flatten.json
python3 -B "$P/xsv_byte_checks.py" "$OUT/xsv" "$OUT/partition/reference" | tee receipts/records.txt
python3 -B "$P/xsv_order_search.py" "$OUT/xsv" "$OUT/partition/reference" | tee -a receipts/records.txt
python3 -B "$dir/verify_probes.py" "$K" receipts/probes.json
