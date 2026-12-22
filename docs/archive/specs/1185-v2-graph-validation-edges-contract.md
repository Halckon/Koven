# SPEC-1185：v2 `graph::validate` 边与结构守卫契约测试

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1180-v2-next`，`bf9d9d67a` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

覆盖 `lang_frontend_kernel::graph::validate` 与 `Edge::successors` 的关键结构边界：重复分支边去重、不可达块非法边优先于可达环、`Root`（`Owned`/`Exclusive`/`Shared`/`Captured`）与 `mutable`/`scoped` 的互斥约束、`BindOwn` 紧邻 `StorageLive` 约束以及 `CallUnit::reserved_receiver` 结构守卫。

## 验收与验证（待本机终端执行）

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/graph_validation_edges_contract.rs crates/lang-frontend-kernel/src/ownership/slots.rs crates/lang-frontend-kernel/src/ownership/slots_kani.rs`
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test graph_validation_edges_contract`
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`
- `python3 scripts/gen_spec_dag.py && python3 scripts/check_docs.py`
