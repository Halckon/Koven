# SPEC-1282：L20 嵌套 Elvis 准入纯标量表达式操作数

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护嵌套 `getOrNull` / `checked*` / `*OrNull` Elvis 链的操作数准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `c6df032a6` |
| 所属 Phase | 2、4、5 |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 的 `nested_scalar_source` 的 `read` 闭包中复用 `pure_copyable_read(inputs, root, 0)`，准入 `Expression::Prefix`（`+`/`-`）与纯标量算术/位运算 `Expression::Binary`（`+`/`-`/`*`/`/`/`%`/`shl`/`shr`/`ushr`/`and`/`xor`/`or`）作为嵌套 Elvis 源（`checked*` 接收者/实参、`getOrNull` 下标、`*OrNull` 接收者）的操作数。
2. 在 `crates/lang-cli/tests/native_cli/checked_integer_composition.rs` 新增 `l20_nested_elvis_supports_scalar_expression_operands_on_both_entries`，覆盖 `checkedPlus`/`checkedMinus` 表达式实参和接收者、`getOrNull` 表达式下标、`toIntOrNull`/`toByteOrNull` 表达式接收者及 `checkedPlus ?: getOrNull` 组合（单文件与项目双入口）。
3. 嵌套 Elvis 右侧为发散表达式（如 `a.checkedPlus(b) ?: a.checkedMinus(c + 1) ?: return -99`）仍受 `expression_falls_through == Some(true)` 约束，不在本片范围。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli checked_integer_composition` | **4/4 通过**（5.31s，含新增 `l20_nested_elvis_supports_scalar_expression_operands_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（24.66s）；`elvis/position.rs` 917 行、`checked_integer_composition.rs` 184 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
