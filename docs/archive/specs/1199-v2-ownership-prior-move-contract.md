# SPEC-1199：v2 `ownership::unique_prior_move` 与 `common_prior_move` 契约测试

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1180-v2-next`，`aee5f793a` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

覆盖 `lang_frontend_kernel::ownership::{unique_prior_move, common_prior_move}`：未初始化根、线性 `Move` 与 `CallUnit(Mode::Own)` 实参定位、双分支不同先前移动点合流返回 `None`，以及双出口共享单一先前移动点时 `unique_prior_move`（`None`）与 `common_prior_move`（`Some(span)`）的语义差异。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/ownership_prior_move_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test ownership_prior_move_contract`：`4 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
