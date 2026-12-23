# SPEC-1236：自有可空调用 Elvis 准入具名变量重赋值右值

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `statement_value` 对具名变量重赋值（`s = ...`）中自有可空调用 Elvis 的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@221d33a01`（`feature/v1-n03-batch14`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`statement_value` 未处理 `Expression::Assignment`，导致 `s = maybeWord(k) ?: "no"`、`out = wrap(maybeWord(k) ?: "none")` 与 `out = "v=${maybeWord(k) ?: "empty"}"` 报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/position.rs`：在 `statement_value` 中准入左值为 `Expression::Name` 且运算符为 `AssignmentOperator::Assign` 的赋值右值（直接 Elvis、调用实参或字符串插值操作数）。`elvis.rs` 保持 1000 行不变。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `owned_call_elvis_runs_in_var_assignment_and_arg_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **48/48 通过**（16.94s），含新增 `owned_call_elvis_runs_in_var_assignment_and_arg_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（25.03s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
