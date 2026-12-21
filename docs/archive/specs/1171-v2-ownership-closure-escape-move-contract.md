# SPEC-1171：v2 `Op::Escape` 与 `Op::MoveCapture` 诊断优先级及根能力契约

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1144-v2-next`，`a093d10ea`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

验证 `Escape` 先查可用性（`MOVE_UNAVAILABLE`）再报 `CLOSURE_ESCAPE`，以及 `MoveCapture` 在借用根报 `ILLEGAL_OWNED_CAPTURE`、在未初始化自有根报 `MOVE_UNAVAILABLE`。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/ownership_closure_escape_move_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test ownership_closure_escape_move_contract -- --nocapture`：`2 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
