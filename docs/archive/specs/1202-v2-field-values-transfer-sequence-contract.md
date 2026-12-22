# SPEC-1202：v2 `field_values::check` 与 `diagnostics` 序列状态转移契约测试

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1180-v2-next`，`fabfe12e6` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

覆盖 `lang_frontend_kernel::field_values::{check, diagnostics}` 的序列状态转移：`Copyable` 字段多次移出保持 `Retained`、单次整根交付返回 `Transferred`、部分移出 `MoveOnly` 字段报 `L0132` 但不消费整根，以及首次整根交付后所有后续字段与整根用途统一报 `L0131` 并溯源到首次整根交付区间。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/field_values_transfer_sequence_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test field_values_transfer_sequence_contract`：`3 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
