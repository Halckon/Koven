# SPEC-1170：v2 `ElementIndex::Known`/`Unknown` 同次调用重叠与分离契约

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1144-v2-next`，`a093d10ea`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

验证不同已知下标允许同次调用双 `Inout`、相同已知下标冲突报 `LOAN_CONFLICT`，以及 `Unknown` 保守与已知下标冲突。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/ownership_element_index_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test ownership_element_index_contract -- --nocapture`：`3 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
