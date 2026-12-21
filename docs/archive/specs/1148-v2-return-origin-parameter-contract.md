# SPEC-1148：v2 `return_origin::check_parameter` 与 `check_units`/`prove_units` 契约验证

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1135-v2-next`，`31f07e9d4`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

验证 `check_parameter` 同根通过与 `L0162` 拒绝，以及 `check_units`/`prove_units` 区分 `OriginUnit::Leaf` 与 `OriginUnit::Wrapper` 失配。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/return_origin_parameter_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test return_origin_parameter_contract -- --nocapture`：`2 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel -q`：全部通过（exit 0）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
