# SPEC-1235：自有可空调用 Elvis 准入 `var` 初始化与表达式体等值比较

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `owned_call_temporary_join` 与 `top_level_value` 对 `var` 初始化及表达式体等值比较位置的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@221d33a01`（`feature/v1-n03-batch14`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`statement_value` 仅准入 `VariableKind::Val` 初始化，导致 `var s = maybeText(k) ?: "no"` 报 `UnsupportedNode`；`owned_call_temporary_join` 的 `RefineBody::Expression` 分支未纳入 `condition_value`，导致 `(maybeText(k) ?: "no") == "ok"` 等表达式体等值比较报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/position.rs`：`statement_value` 对 `LocalVariable` 初始化同时准入 `VariableKind::Val | VariableKind::Var`；新增 `expr_body_position` 合并 `interpolation_operand` 与 `condition_value`。
   - `crates/lang-codegen/src/ssa/refine/elvis.rs`：`owned_call_temporary_join` 的 `RefineBody::Expression` 分支改调 `position::expr_body_position(inputs, body, expression)`（净增 0 行，保持 1000 行）。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `owned_call_elvis_runs_in_var_init_and_expr_body_equality_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **47/47 通过**（14.16s），含新增 `owned_call_elvis_runs_in_var_init_and_expr_body_equality_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（23.93s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
