# SPEC-1200：v2 `destructure::check` 字段重排析构顺序与 `prior_handoff` 契约测试

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1180-v2-next`，`810cc18ed` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

覆盖 `lang_frontend_kernel::destructure::check`：三字段 `LexicalResource` 按模式绑定逆序析构并跳过已交付字段、`prior_handoff` 对移动专属根与 `Copy` 根的差异判定，以及重复使用已移动绑定时 `Rejected` 携带的 `origin` 与 `parameter`。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/destructure_temporary_and_order_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test destructure_temporary_and_order_contract`：`3 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
