# SPEC-1130：v2 `uniform_returns` 与 `conditional_returns` 契约验证

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 的返回块无条件/条件清理摘要合流语义 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1128-v2-next`，`3da6e654e` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 目标

在不改动 `lang-frontend-kernel` 生产代码（保持零依赖与 `#![forbid(unsafe_code)]`，遵守 ADR-0048 影子模式边界）且与已有三个开放 PR 保持 `crates/` 与 `scripts/` 零文件重叠的前提下，新增集成测试 `crates/lang-frontend-kernel/tests/cleanup_uniform_and_conditional_contract.rs`，补齐 `cleanup::uniform_returns` 与 `cleanup::conditional_returns` 的公开契约验证。

## 范围

- 共享 `Init` 菱形：`uniform_returns`、`conditional_returns`（`GuardedAction::Always`）与 `cleanup::plan` 一致，保持逆声明序。
- 单臂部分移动：`uniform_returns` 返回 `Unsupported("return cleanup depends on the path")`，`conditional_returns` 返回 `GuardedAction::IfOwned`。
- 双臂不同 `Init` 与空臂合流：`Multiple` 吸收空槽不恢复身份，两者均返回 `Unsupported`。
- 多返回块独立汇总且忽略不可达返回块。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/cleanup_uniform_and_conditional_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test cleanup_uniform_and_conditional_contract -- --nocapture`：`4 passed; 0 failed`（0.00s）。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel`：全部通过（exit 0）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
