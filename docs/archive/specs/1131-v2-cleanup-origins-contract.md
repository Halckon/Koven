# SPEC-1131：v2 `cleanup::return_resources` 来源并集与摘要一致性契约验证

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 的返回槽 `OwnerResources` 来源并集、`always_owned` 判定及与 `plan`/`uniform_returns`/`conditional_returns` 的一致性 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1128-v2-next`，`d28cb8133` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 目标

在不改动 `lang-frontend-kernel` 生产代码（保持零依赖与 `#![forbid(unsafe_code)]`，遵守 ADR-0048 影子模式边界）且与已有三个开放 PR 保持 `crates/` 与 `scripts/` 零文件重叠的前提下，新增集成测试 `crates/lang-frontend-kernel/tests/cleanup_origins_contract.rs`，验证 `cleanup::return_resources` 的来源并集与跨 API 一致性。

## 范围

- `One`/`Many`/空臂四路汇合：`origins` 准确合并全部构造点且 `always_owned == false`。
- `Transfer` 与多 owner 独立 `always_owned` 标志、逆声明序与 `Sites` 子集共享。
- `ReplaceFresh` 菱形上与独立投影 `cleanup::plan`、`uniform_returns`、`conditional_returns` 的一致性不变量。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/cleanup_origins_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test cleanup_origins_contract -- --nocapture`：`3 passed; 0 failed`（0.00s）。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel`：全部通过（exit 0）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
