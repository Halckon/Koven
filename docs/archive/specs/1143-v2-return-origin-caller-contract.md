# SPEC-1143：v2 `return_origin::caller` 多单元边界、参数置换恢复与作用域结束契约

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1135-v2-next`，`31f07e9d4`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

验证 `check_in_wrapper`/`check_in_caller_file` 保留 leaf 字段身份并按调用方长度优先拒绝越界事件、`diagnostics` 在 `ArgumentOrder::Reversed` 下保留首次移动起因 `L0131`/`L0135`，以及 `check_at_scope_exit` 的 `Event::End` 唯一边界要求。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/return_origin_caller_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test return_origin_caller_contract -- --nocapture`：`3 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
