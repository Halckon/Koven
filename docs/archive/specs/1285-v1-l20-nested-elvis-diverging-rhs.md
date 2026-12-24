# SPEC-1285：L20 嵌套 Elvis 准入内层发散右侧

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护标量嵌套 Elvis 链（如 `a ?: b ?: return -99`）时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `55c8a03bb` |
| 所属 Phase | 3、4、5 |
| 路线图 | [L20](../../roadmap/by-stage.md)、[N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis.rs` 的 `copyable_value_join` 中，移除对嵌套标量 Elvis 内层右侧 `expression_falls_through == Some(true)` 的额外限制，使 `a.checkedPlus(b) ?: a.checkedMinus(c + 1) ?: return -99` 等右结合链在外层 `copyable_value_join` 准入后，交由内层 `copyable_diverging_elvis` / `returning_scalar_elvis` 递归检查并降低（外层自身的右侧仍要求 `expression_falls_through == Some(true)`）。
2. 在 `crates/lang-cli/tests/native_cli/checked_integer_composition.rs` 新增 `l20_nested_elvis_supports_diverging_rhs_on_both_entries`，覆盖 `checkedPlus`/`checkedMinus` 2 层与 3 层 `return`、`List<Int>.getOrNull` `return` 与循环 `break`、以及 `Long.toIntOrNull` `return`（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli checked_integer_composition` | **5/5 通过**（3.62s，含新增 `l20_nested_elvis_supports_diverging_rhs_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（22.98s）；`elvis.rs` 996 行、`checked_integer_composition.rs` 229 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
