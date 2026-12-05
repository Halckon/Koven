#!/usr/bin/env bash
set -euo pipefail

if [[ $# -ne 2 && ( $# -ne 3 || ${3-} != --field-reborrow ) ]]; then
    echo "Usage: replay_phase2_baseline.sh HOST_REF FRONTEND_REF [--field-reborrow]" >&2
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
exclusions=(":(exclude)$kernel" ":(exclude)$fixture")
if [[ $# -eq 3 ]]; then
    # scripts 是命名空间包，不能让前端快照的包初始化代码参与宿主重放。
    exclusions+=(":(exclude)scripts/__init__.py")
fi
git archive "$frontend" -- . "${exclusions[@]}" | extract_snapshot
git archive "$host" -- "$kernel" "$fixture" | extract_snapshot
(
    cd "$snapshot"
    export CARGO_TARGET_DIR="$PWD/target"
    cargo test --locked --offline --manifest-path "$manifest"
    if [[ $# -eq 3 ]]; then
        # 保留归档根目录，忽略调用方的 Python 环境变量和已安装的同名包。
        python3 -E -S -m scripts.loan_kernel.field_reborrow_matrix --frontend
    fi
)
