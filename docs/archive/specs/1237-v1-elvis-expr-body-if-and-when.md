# SPEC-1237：自有可空调用 Elvis 准入表达式体 `if` 与无 subject `when` 分支

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `expr_body_position` 对表达式体 `if`/`when` 分支尾值中自有可空调用 Elvis 的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@221d33a01`（`feature/v1-n03-batch14`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`expr_body_position` 未遍历 `Expression::If` 与无 subject `Expression::When` 的分支尾值，导致 `fun pickIf(k: Int): String = if (k >= 0) maybeTag(k) ?: "zero" else "neg"` 与 `when { ... -> maybeTag(k) ?: ... }` 报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/position.rs`：扩展 `expr_body_position` 递归检查 `if` 条件/分支及无 subject `when` 各分支尾值（新增 `control_branch_value`）。`elvis.rs` 保持 1000 行不变。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `owned_call_elvis_runs_in_expr_body_if_and_when_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **49/49 通过**（18.67s），含新增 `owned_call_elvis_runs_in_expr_body_if_and_when_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（25.14s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
