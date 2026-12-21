# SPEC-1173：v2 200 组 `scoped` 显式寿命 DAG 的 `dag_flags` vs `flow_flags` 差分一致性

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1144-v2-next`，`a093d10ea`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

在 200 组确定性随机 `scoped: true` DAG 上验证 `check_flow`、`dag_flags`、`flow_flags` 接受/拒绝一致，且接受用例的 `returns`/`overwrites`/`storage_ends`/`flags`/`writes`/`immediate` 完全相等。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/ownership_scoped_flow_vs_dag_parity.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test ownership_scoped_flow_vs_dag_parity -- --nocapture`：`1 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
