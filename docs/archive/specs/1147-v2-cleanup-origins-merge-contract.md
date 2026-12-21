# SPEC-1147：v2 `cleanup::return_resources` 合流、部分持有与多出口逆声明序契约

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1144-v2-next`，`a093d10ea`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

验证菱形双臂初始化合并 `origins` 且 `always_owned == true`、单臂初始化为 `always_owned == false`，以及多出口按逆声明序输出独立的 `OwnerResources`。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/cleanup_origins_merge_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test cleanup_origins_merge_contract -- --nocapture`：`3 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
