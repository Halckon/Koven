# SPEC-1132：v2 `ownership::check_flow` 借用与字段交互契约验证

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 借用局部与写入、分量移出、逃逸、替换及存储边界的交互优先级 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1128-v2-next`，`d07f4a84d` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

- 共享字段借用允许写兄弟字段、拒绝写同字段。
- 独占借用期间拒绝 `Shared` 调用、`ReplaceFresh`、`ReplaceFrom`，关闭后全部恢复合法。
- `MoveComponent` 借用冲突优先于分量拒绝；`Escape` 在未初始化时优先报 `MOVE_UNAVAILABLE`，可用时报错 `CLOSURE_ESCAPE`。
- 借用持有期间 `StorageDead` 冲突。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/ownership_borrows_and_fields_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test ownership_borrows_and_fields_contract -- --nocapture`：`4 passed; 0 failed`（0.00s）。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel -q`：全部通过（exit 0）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
