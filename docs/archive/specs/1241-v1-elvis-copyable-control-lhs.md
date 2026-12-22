# SPEC-1241：Copyable Elvis 左侧准入纯 `if` 与 `when` 可空表达式

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `copyable_value_join` 对 Elvis 左侧纯 Copyable `if`/`when` 表达式的准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@221d33a01`（`feature/v1-n03-batch14`） |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 根因：`copyable_value_join` 仅接受调用临时值、字段投影、查表、局部变量或参数作为 Elvis 左侧，导致 `(if (flag) x else null) ?: 0` 与 `(when (k) { 0 -> x; 1 -> 42; else -> null }) ?: -1` 报 `UnsupportedNode`。
2. 修复：
   - `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs`：新增 `copyable_control_lhs`，准入无副作用、条件为简单布尔读取或 `boolean_fallback`、分支尾值为 `wrapper`/`payload`/`Nothing?` 纯 Copyable 读取、构造或嵌套控制表达式的 `Expression::If`（含 `else`）与 `Expression::When`。
   - `crates/lang-codegen/src/ssa/refine/elvis/position.rs`：重新导出 `copyable_control_lhs`。
   - `crates/lang-codegen/src/ssa/refine/elvis.rs`：在 `call_temporary` 中接入 `position::copyable_control_lhs`，并收紧相邻行以保持在 1000 行上限以内（现为 998 行）。
3. 回归测试（`crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs`）：新增 `copyable_elvis_admits_if_and_when_on_lhs_on_both_entries`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **53/53 通过**（18.19s），含新增 `copyable_elvis_admits_if_and_when_on_lhs_on_both_entries`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（28.04s）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
