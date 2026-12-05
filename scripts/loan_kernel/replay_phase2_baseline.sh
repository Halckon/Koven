#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 2 ]]; then
    echo "Usage: replay_phase2_baseline.sh HOST_REF FRONTEND_REF" >&2
    exit 2
fi

cd "$(dirname "${BASH_SOURCE[0]}")"
cd "$(git rev-parse --show-toplevel)"
host=$(git rev-parse --verify --end-of-options "$1^{commit}")
frontend=$(git rev-parse --verify --end-of-options "$2^{commit}")
kernel=scripts/loan_kernel
manifest=$kernel/phase2_replay/Cargo.toml
fixture=crates/lang-frontend/tests/fixtures/phase3/structural-fail/partial-move.ko
printf 'host=%s\nfrontend=%s\n' "$host" "$frontend"
git cat-file -e "$host:$manifest"

snapshot=$(mktemp -d "${TMPDIR:-/tmp}/koven-phase2-replay.XXXXXXXX")
trap 'rm -rf -- "$snapshot"' EXIT

# tar 读到归档结束标记就可能退出。读完尾部填充，避免 git archive 写入时收到 SIGPIPE。
extract_snapshot() {
    tar -x -C "$snapshot" && cat >/dev/null
}

# 从前端快照排除宿主输入，防止新版本增加的测试在覆盖旧宿主后仍被 Cargo 发现。
git archive "$frontend" -- . ":(exclude)$kernel" ":(exclude)$fixture" | extract_snapshot
git archive "$host" -- "$kernel" "$fixture" | extract_snapshot
(
    cd "$snapshot"
    CARGO_TARGET_DIR="$PWD/target" cargo test --locked --offline --manifest-path "$manifest"
)
