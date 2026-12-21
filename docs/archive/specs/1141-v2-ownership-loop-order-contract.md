# SPEC-1141：v2 `ownership::check_flow_in_loop_order_with_round` 静音集合、嵌套回边与条件链契约

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1135-v2-next`，`31f07e9d4`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

验证 `quiet` 静音循环头仅消掉回边拒绝且不静音非循环头/首轮错误/循环后读取，活跃内层循环在外层静音时仍保留拒绝，以及条件链 `bodies` 下静音跳过提前退出重放但保留正常出口移出。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/ownership_loop_order_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test ownership_loop_order_contract -- --nocapture`：`3 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
