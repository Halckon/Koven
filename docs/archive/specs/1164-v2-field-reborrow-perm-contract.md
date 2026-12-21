# SPEC-1164：v2 `field_reborrow` 多实参置换、`diagnostics` 恢复与结构守卫契约

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 对应公开接口契约 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1144-v2-next`，`a093d10ea`（`main`） |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 范围

验证 `N=3` 置换下 `diagnostics` 按源码顺序报告 `L0134`/`L0135` 且失败访问不写入 `granted`、`Root::ParentLoan(Shared)` 允许重复共享但拒绝 `Inout`，以及非法置换与 `&` 标记失配在语义拒绝前报 `Invalid`。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/field_reborrow_perm_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test field_reborrow_perm_contract -- --nocapture`：`3 passed; 0 failed`。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
