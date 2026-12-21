# SPEC-1153：v2 `analyze`/`return_flags` 与 `check_flow`/`dag_flags`/`flow_flags` 差分一致性

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1135-v2-next`，`31f07e9d4`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

在 300 组确定性随机非作用域 `LexicalResource` DAG 上验证 `analyze` 与 `check_flow` 接受/拒绝一致，且接受用例的 `return_flags`、`dag_flags` 与 `flow_flags` 完全相等。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/ownership_analyze_vs_flow_parity.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test ownership_analyze_vs_flow_parity -- --nocapture`：`1 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel -q`：全部通过（exit 0）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
