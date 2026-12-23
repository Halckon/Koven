# SPEC-1245：自有可空调用 Elvis 准入 `String` 拼接操作数位置

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `elvis/position.rs` 对 `String` `+` 拼接操作数的准入规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch14@2f42bb8d0`（`feature/v1-n03-batch15`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`elvis/position.rs` 的 `statement_value`（`val`/`var` 初始化、`return`、具名变量重赋值）与 `expr_body_position` 已准入插值与等值比较操作数，但未覆盖 `String` `+` 拼接操作数，导致 `fun fmt(k: Int): String = (maybeStr(k) ?: "x") + "!"` 与 `out = (maybeStr(k) ?: "b") + "!"` 报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/position.rs`：新增 `string_concat_operand`（校验结果为 `String` 且运算符为 `BinaryOperator::Add`，覆盖左操作数及其嵌套左链，以及左操作数为字面量/变量名/字符串时的右操作数），并在 `statement_value`（初始化/`return`/重赋值）与 `expr_body_position` 中调用。`elvis.rs` 保持 998 行不变，`position.rs` 为 876 行。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `owned_call_elvis_runs_in_string_concat_and_var_assign_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **57/57 通过**（21.41s），含新增 `owned_call_elvis_runs_in_string_concat_and_var_assign_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（28.28s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
