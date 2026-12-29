#!/usr/bin/env bash
# Use the same merged text project for Ledger and jq. Keep absolute and
# equal-program-name diagnostics separate.
set -euo pipefail
: "${K:?}" "${P:?}" "${JQ_SRC:?}" "${JQ_REF:?}" "${OUT:?}"
test "$(git -C "$JQ_SRC" rev-parse HEAD)" = 71c2ab509a8628dbbad4bc7b3f98a64aa90d3297
mkdir "$OUT"
cd "$OUT"
entry=jq.run
if [[ $(uname -s) == Darwin ]]; then entry=jq.runDarwin; fi
"$K" build --project "$P/text/project.toml" --entry "$entry" -o jq
mkdir receipts
printf '%s\n' "$entry" >receipts/entry.txt
sha256sum jq "$JQ_REF" > receipts/executables.sha256
for check in jq_file_checks jq_file_errors jq_atom_checks jq_escape_order jq_filter_checks \
             jq_diagnostics jq_literals jq_decimals jq_decimal_compare; do
    python3 -B "$P/$check.py" "$JQ_REF" "$PWD/jq" "receipts/$check.json"
done
python3 -B "$P/jq_numeric_upstream.py" "$JQ_SRC" "$JQ_REF" "$PWD/jq" "receipts/jq_numeric_upstream.json"
python3 -B "$P/jq_entry_checks.py" "$JQ_SRC" "$JQ_REF" "$PWD/jq" "receipts/jq_entry_checks.json"
python3 -B "$P/jq_order_checks.py" "$JQ_REF" "$PWD/jq" "receipts/jq_order_checks.json"
{
    python3 -B "$P/jq_raw_checks.py" "$PWD/jq" "$JQ_REF"
    python3 -B "$P/jq_input_checks.py" "$PWD/jq" "$JQ_REF"
    python3 -B "$P/jq_chain_checks.py" "$JQ_REF" "$PWD/jq"
    python3 -B "$P/jq_escape_checks.py" "$JQ_REF" "$PWD/jq"
} | tee receipts/checks.txt
python3 -B "$P/jq_raw_upstream.py" "$JQ_SRC/tests/shtest" "$JQ_REF" "$PWD/jq" | tee receipts/shtest.txt
