# SPEC-1201：v2 `field_reborrow::check_with_bindings` 与 `diagnostics` 三实参契约测试

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1180-v2-next`，`f43831cfb` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

覆盖 `lang_frontend_kernel::field_reborrow::{check_with_bindings, diagnostics}` 在 `N = 3` 下的行为：重排形参绑定、失败的 `L0134` 独占访问不建立借用（后续同字段 `Borrow` 读取不误报 `L0135`），以及共享父借用下多处独占字段重借统一归因到根绑定。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/field_reborrow_multi_arg_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test field_reborrow_multi_arg_contract`：`3 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
