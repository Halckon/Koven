# SPEC-1142：v2 `BorrowKind` 与 `receiver` 两阶段借用契约

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1135-v2-next`，`31f07e9d4`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

验证 `BorrowKind::Exclusive`/`Reserved` 结构守卫、`Reserved`/`IterationSource` 在 `Root::Shared` 上优先报 `LOAN_CONFLICT` 而非 `MOVE_BORROWED`、独占开启先查可变性再查可用性且拦截共享读取，以及 `receiver::check`/`check_then_return` 区分 `InnerReturn`/`CallReturn`/`Move`。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/ownership_loan_and_borrow_kind_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test ownership_loan_and_borrow_kind_contract -- --nocapture`：`4 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
