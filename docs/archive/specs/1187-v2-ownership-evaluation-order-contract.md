# SPEC-1187：v2 `ownership::check_flow_in_evaluation_order` 替换求值次序契约测试

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1180-v2-next`，`ce124822f` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

覆盖 `lang_frontend_kernel::ownership::check_flow_in_evaluation_order` 的公开契约：已登记 `(target_name, rhs_span)` 时右值区间内的拒绝抑制 `Op::ReplaceFresh` 目标的 `LOAN_CONFLICT`、未登记或右值无错/拒绝在右值外/登记区间非法时保留 `LOAN_CONFLICT`、跨块右值分支合流抑制，以及与循环 `quiet`/`bodies` 和 `first_round` 标记的交互。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/ownership_evaluation_order_contract.rs`
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test ownership_evaluation_order_contract`
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`
- `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py`
