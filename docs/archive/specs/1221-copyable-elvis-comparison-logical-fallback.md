# SPEC-1221：Copyable Elvis 右侧支持比较与逻辑二元运算回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 右侧比较与逻辑二元运算回退准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch13@b86b9e5df` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 的 `pure_scalar_binary_fallback` 中，将 `is_pure_op` 扩展至比较运算符（`<`/`>`/`<=`/`>=`/`==`/`!=`）与逻辑运算符（`&&`/`||`）。
2. 在 `is_pure_operand` 的 `Expression::Prefix` 分支中同时接入 `boolean_not_fallback(inputs, root, ty)`，使 `a || !b` 等纯逻辑组合可通过准入。
3. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `copyable_elvis_comparison_and_logical_binary_fallback_runs_on_both_entries`（覆盖 `a < b`、`a == b`、`a && b`、`a || !b`，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **44/44 通过**（24.09s，含新增 `copyable_elvis_comparison_and_logical_binary_fallback_runs_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（36.54s）；`elvis.rs` 989 行、`elvis/position.rs` 763 行、`nullable_elvis_extended.rs` 290 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
