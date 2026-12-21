# SPEC-1129：v2 `linear_diagnostics`、`prior_move` 与 `loop_order` 契约验证

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查 `lang-frontend-kernel` 的单块线性多错诊断、唯一/共同先前消费点与循环回边重排语义 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/spec-1128-v2-next`，`cfbf8d343` |
| 所属 Phase | 2（ADR-0048 影子验证 / 离线内核规格测试） |
| 依赖 | 无 |

## 目标

在不改动 `lang-frontend-kernel` 生产代码（保持零依赖与 `#![forbid(unsafe_code)]`，遵守 ADR-0048 影子模式边界）且与已有三个开放 PR 保持 `crates/` 与 `scripts/` 零文件重叠的前提下，新增集成测试 `crates/lang-frontend-kernel/tests/linear_and_prior_move_contract.rs`，覆盖尚未建立独立契约测试的四个 `ownership` 公开入口。

## 范围

- `ownership::linear_diagnostics`：拒绝多块/非返回块、未初始化 `prior_move: None`、`Move`/`CallUnit(Own)`/`Transfer` 记录来源、同调用多拒绝按求值顺序输出、`ReplaceFresh` 清除旧 `prior_move`。
- `ownership::unique_prior_move` 与 `ownership::common_prior_move`：单次移动、分支不同站点冲突、单臂移动合流、多失败操作同源分歧（`unique` 返回 `None`、`common` 返回 `Some`）、未初始化返回 `None`、`ReplaceFrom` 定位 RHS。
- `ownership::check_flow_in_loop_order` 与 `check_flow_in_loop_order_with_round`：安静循环、首轮拒绝（`first_round == true`）、回边拒绝（`first_round == false`）与 `check_flow` 判定一致，以及 `quiet` 循环头静默跨回边拒绝。

## 验收与验证

- `rustfmt --edition 2024 --check crates/lang-frontend-kernel/tests/linear_and_prior_move_contract.rs` 通过。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel --test linear_and_prior_move_contract -- --nocapture`：`4 passed; 0 failed`（0.00s）。
- `cargo clippy --locked --offline -j1 -p lang-frontend-kernel --tests -- -D warnings`：通过（0 警告）。
- `cargo test --locked --offline -j1 -p lang-frontend-kernel`：全部通过（exit 0）。
- `python3 scripts/gen_spec_dag.py` 与 `python3 scripts/check_docs.py` 通过。
