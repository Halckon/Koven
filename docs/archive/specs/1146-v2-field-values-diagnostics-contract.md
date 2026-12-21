# SPEC-1146：v2 `field_values` 的 `Copyable`/部分移出/整值转移与 `diagnostics` 恢复契约

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1144-v2-next`，`a093d10ea`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

验证 `Copyable` 字段读取保留根直到整值转移、MoveOnly 字段部分移出报 `L0132` 且不消费根使得后续整值交付成功、交付后再使用报 `L0131` 指向首次交付，以及乱序/owner/类型错误报 `Invalid`。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/field_values_diagnostics_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test field_values_diagnostics_contract -- --nocapture`：`3 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
