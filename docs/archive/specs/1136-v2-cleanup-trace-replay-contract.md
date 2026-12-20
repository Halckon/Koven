# SPEC-1136：v2 `cleanup::trace` 的 `replay`/`all_returns`/`verify` 契约验证

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1135-v2-next`，`31f07e9d4`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

验证 `trace::verify` 接受合法回放并拒绝乱序/缺失/多余/篡改 `Disposition` 与 `occurrence`，以及两轮循环 `occurrence` 依次为 `1`/`2` 且 `all_returns` 拒绝环。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/cleanup_trace_replay_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test cleanup_trace_replay_contract -- --nocapture`：`2 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel -q`：全部通过（exit 0）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
