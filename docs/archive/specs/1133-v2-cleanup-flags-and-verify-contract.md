# SPEC-1133：v2 `cleanup::verify` 与 `dag_flags`/`flow_flags`/`return_flags` 契约验证

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 清理计划篡改拒绝及标志计划跨入口等价性 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1128-v2-next`，`SPEC-1132` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

- `cleanup::verify` 接受合法 `plan`，并拒绝缺路径键、多余路径键、动作逆序被翻转、缺动作、多余动作与 `ResourceId` 篡改。
- 混合 `LexicalResource` + `PureMoveOnly` 菱形 DAG 上 `dag_flags` 与 `flow_flags` 完全等价，且 `PureMoveOnly` 只进入 `immediate.storage_ends`。
- 非显式寿命 DAG 上 `return_flags` 与 `dag_flags` 投影完全相等。
- 可达环上 `dag_flags` 返回 `Unsupported("reachable cycle")`，而 `flow_flags` 接受并记录循环体 `storage_ends`。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/cleanup_flags_and_verify_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test cleanup_flags_and_verify_contract -- --nocapture`：`4 passed; 0 failed`（0.00s）。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel -q`：全部通过（exit 0）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
