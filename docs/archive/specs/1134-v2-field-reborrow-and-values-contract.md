# SPEC-1134：v2 `field_reborrow` 与 `field_values` 诊断及排列契约验证

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 多错 `diagnostics` 与形参排列校验语义 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1128-v2-next`，`SPEC-1133` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

- `field_reborrow::diagnostics` 按顺序返回全部冲突与不可写拒绝，首错与 `field_reborrow::check` 一致。
- `field_reborrow::check_with_bindings` 拒绝非法形参排列，合法排列 `[0, 1]` 与 `[1, 0]` 均检测到同字段 `Inout` 重叠。
- `field_values::diagnostics` 在整值移出后按源码顺序报告全部后续字段/整值拒绝，首错与 `field_values::check` 一致。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/field_reborrow_and_values_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test field_reborrow_and_values_contract -- --nocapture`：`3 passed; 0 failed`（0.00s）。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel -q`：全部通过（exit 0）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
