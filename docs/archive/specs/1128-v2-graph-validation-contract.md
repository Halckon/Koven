# SPEC-1128：v2 `graph::validate` 结构校验、不支持边界与拓扑序契约验证

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 的 `graph::validate` 与 `ownership::check_flow` 准入分流 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1128-v2-next`，`78c5a6232`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 目标

在不改动 `lang-frontend-kernel` 生产代码（保持零依赖与 `#![forbid(unsafe_code)]`，遵守 ADR-0048 影子模式边界）且与已有开放 PR 保持 `crates/` 与 `scripts/` 零文件重叠的前提下，新增公开入口契约测试 `crates/lang-frontend-kernel/tests/graph_validation_contract.rs`，补齐 `graph::validate` 与 `ownership::check_flow` 的结构校验及边界分流验证。

## 范围

- `Root` 能力（`Owned` / `Exclusive` / `Shared`）与 `mutable`/`scoped` 组合的完整 `3 × 2 × 2 = 12` 真值表。
- `StorageLive`/`StorageDead`、`BindOwn`、`ReplaceFresh`、`ReplaceFrom` 的结构约束，以及可达/不可达块上的 `Unsupported` 分流。
- `CallUnit`（参数个数、区间顺序、`receiver` 位置、Own 字段 Copyable 约束）与 `CallSharedFieldOwn`（模式组合及非 Copyable 字段的可达性判定）。
- `Write`、`MoveComponent`、`Escape` 约束与 `DuplicateFields::AllowIdentical` 下的 `FieldAccess` 冲突检测。
- `Edge::successors` 分支去重/保序与 `validate` vs `check_flow` 在可达环、不可达自环上的准入分流。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/graph_validation_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test graph_validation_contract -- --nocapture`：`5 passed; 0 failed`（0.00s）。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel`：全部通过（exit 0）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
