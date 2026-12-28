#!/usr/bin/env bash
# All references live outside the checkout, pinned in upstream.sh.
set -euo pipefail
: "${P:?}" "${K:?}" "${WORK:?}" "${EVIDENCE:?}"
up="$WORK/upstream"
drivers=repair/bench/v1-repairs
pattern() {
    local app=$1
    local ref="$up/bin/$app"
    python3 -B "$P/pattern_ranges.py" "$app" "$ref" "$WORK/$app" | tee "$EVIDENCE/$app-range.txt"
    sha256sum "$WORK/$app" "$ref" > "$EVIDENCE/$app.sha256"
}
case "$1" in
matrix)
    bash bench/v1/upstream.sh matrix-cli
    python3 -B "$drivers/map_key_probe.py" "$K" "$WORK/probe"
    cp "$WORK/probe/checks.json" "$EVIDENCE/map.json"
    python3 -B bench/v1/matrix_examples.py "$K" "$P" "$WORK" "$EVIDENCE/matrix.json"
    ;;
goawk)
    bash bench/v1/upstream.sh go
    bash bench/v1/upstream.sh goawk-cli
    export PATH="$WORK/go/bin:$PATH" GOTOOLCHAIN=local GOTELEMETRY=off
    (cd "$P/text" && go run gen_awk_properties.go > "$WORK/properties.ko" && cmp src/goawk/properties.ko "$WORK/properties.ko")
    "$K" build --project "$P/text/project.toml" --entry goawk.run -o "$WORK/goawk"
    pattern goawk
    ref="$up/bin/goawk"
    python3 -B "$P/unicode_checks.py" "$WORK/goawk" "$ref" | tee "$EVIDENCE/unicode.txt"
    python3 -B "$P/awk_property_checks.py" "$WORK/goawk" "$ref" | tee "$EVIDENCE/awk-properties.txt"
    python3 -B "$P/awk_cli_upstream.py" "$up/goawk" "$ref" "$WORK/goawk" "$EVIDENCE/awk-cli.json"
    python3 -B "$P/pattern_upstream.py" goawk "$up/goawk" "$ref" "$WORK/goawk" "$EVIDENCE/original-goawk.json"
    ;;
ledger)
    bash bench/v1/build_ledger_legacy.sh --ledger-only
    python3 -B "$drivers/posting_reports.py" "$WORK" "$K" "$P" "$EVIDENCE/ledger" | tee "$EVIDENCE/targeted.txt"
    ;;
jq)
    bash bench/v1/upstream.sh jq-cli
    "$K" build --project "$P/text/project.toml" --entry jq.run -o "$WORK/jq"
    pattern jq
    python3 -B "$P/jq_escape_checks.py" "$up/bin/jq" "$WORK/jq" | tee "$EVIDENCE/jq-escapes.txt"
    python3 -B "$P/jq_chain_checks.py" "$up/bin/jq" "$WORK/jq" | tee "$EVIDENCE/jq-chains.txt"
    python3 -B "$P/pattern_upstream.py" jq "$WORK/extended/ref/jq" "$up/bin/jq" "$WORK/jq" "$EVIDENCE/original-jq.json"
    ;;
rust)
    bash bench/v1/upstream.sh rg-cli
    bash bench/v1/upstream.sh xsv-cli
    "$K" build --project "$P/project.toml" --entry rg.run -o "$WORK/rg"
    "$K" build --project "$P/text/project.toml" --entry csvtool.run -o "$WORK/xsv"
    pattern rg
    pattern xsv
    python3 -B "$P/rg_unicode_checks.py" "$WORK/rg" "$up/bin/rg" | tee "$EVIDENCE/rg-unicode.txt"
    python3 -B "$P/rg_mode_checks.py" "$WORK/rg" "$up/bin/rg" | tee "$EVIDENCE/rg-modes.txt"
    python3 -B "$P/xsv_byte_checks.py" "$WORK/xsv" "$up/bin/xsv" | tee "$EVIDENCE/xsv-bytes.txt"
    python3 -B "$P/xsv_order_search.py" "$WORK/xsv" "$up/bin/xsv" | tee "$EVIDENCE/xsv-search.txt"
    python3 -B "$drivers/rust_text.py" xsv "$up/bin/xsv-test" "$up/bin/xsv" "$WORK/xsv" "$EVIDENCE/xsv-upstream.json"
    ;;
*) exit 2 ;;
esac
