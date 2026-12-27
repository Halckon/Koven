#!/usr/bin/env bash
# Complete bounded composition. No caller-selectable skip controls.
set -euo pipefail
cd "$(dirname "$0")/.."
# Diagnostics are CI/Linux-only and cannot replace the composition exit status.
if [[ "${GITHUB_ACTIONS:-}" == true && "${RUNNER_OS:-}" == Linux ]]; then
  python3 scripts/ci_disk_usage.py after-cache || true
  python3 scripts/ci_disk_usage.py monitor &
  disk_monitor=$!
  trap 'kill "$disk_monitor" 2>/dev/null || true; wait "$disk_monitor" 2>/dev/null || true' EXIT
fi
bash scripts/check_core.sh
# Both integration crates have just built their public binaries in this target.
debug_dir="${CARGO_TARGET_DIR:-target}/debug"
python3 scripts/check_lsp_source_graph.py "$debug_dir/kovenc" "$debug_dir/lang-lsp"
python3 scripts/check_ownership_k02_entries.py --cli "$debug_dir/kovenc" --lsp "$debug_dir/lang-lsp"
cargo test --locked -p lang-frontend --test ownership_iteration
cargo test --locked -p lang-frontend --test unit_iteration_nested_capture_scope
cargo test --locked -p lang-frontend --test unit_iteration_sources
cargo test --locked -p lang-frontend --test unit_map_iteration_sources
bash scripts/check_stage_integration.sh
# Core already executes all codegen tests; stage owns the other Guide targets.
cargo test --locked -p lang-frontend --test guide_litmus
python3 scripts/check_tutorial.py
python3 scripts/check_kovenlings.py
python3 scripts/check_api_examples.py > /dev/null
python3 scripts/check_agent_pilot.py --cli "$debug_dir/kovenc"
python3 scripts/check_agent_navigation.py --cli "$debug_dir/kovenc" --lsp "$debug_dir/lang-lsp"
python3 scripts/check_agent_project_tests.py --cli "$debug_dir/kovenc"
