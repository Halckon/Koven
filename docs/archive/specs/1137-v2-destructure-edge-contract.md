# SPEC-1137：v2 `destructure::check` 边界、`copy` 与混用绑定契约验证

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1135-v2-next`，`31f07e9d4`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

验证 `copy` 标志与字段能力不一致及早于 `initializer` 的使用报 `Invalid`，`prior_handoff` 拒绝非可复制根并允许可复制根，混用绑定准确返回 `handoffs` 与逆序 `drops`。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/destructure_edge_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test destructure_edge_contract -- --nocapture`：`3 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel -q`：全部通过（exit 0）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
