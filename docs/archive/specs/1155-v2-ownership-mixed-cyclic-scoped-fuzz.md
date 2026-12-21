# SPEC-1155：v2 1,000 组混合 CFG（循环 + `scoped` + `BorrowKind` + 多出口）压力与差分测试

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1144-v2-next`，`a093d10ea`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

在 1,000 组确定性随机混合 CFG（循环、`scoped` 显式寿命槽、4 种 `BorrowKind`、多出口返回）上验证 `check_flow` 与 `check_flow_in_loop_order`（无静音集合）判定种类一致、重复执行完全确定且无 panic，同时覆盖 `ok`/`reject`/`invalid` 三类结局。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/ownership_mixed_cyclic_scoped_fuzz.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test ownership_mixed_cyclic_scoped_fuzz -- --nocapture`：`1 passed; 0 failed`（0.03s）。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
