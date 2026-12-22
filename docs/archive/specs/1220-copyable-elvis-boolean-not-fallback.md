# SPEC-1220：Copyable `Boolean?` Elvis 右侧支持纯逻辑非前缀回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable `Boolean?` Elvis 右侧逻辑非回退准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch13@1e4f03588` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 新增 `boolean_not_fallback`：准入 `Boolean?` Elvis 右侧的纯 `PrefixOperator::Not` 前缀表达式（如 `!flag`、`!false`、`!(!flag)`），操作数仅限会 fall-through 的 `Boolean` 字面量、具名读取或嵌套逻辑非前缀（深度上限 64）。
2. 在 `crates/lang-codegen/src/ssa/refine/elvis.rs` 的 `copyable_value_join` 的 `Expression::Prefix` 分支中接入 `position::boolean_not_fallback`。
3. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `copyable_elvis_boolean_not_fallback_runs_on_both_entries`（覆盖 `!flag`、`!false`、`!(!flag)`，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `nullable_elvis_extended::copyable_elvis_boolean_not_fallback_runs_on_both_entries` | **1/1 通过**（3.41s，修正 `!!flag` 词法撞上非空断言为 `!(!flag)` 后）；其余 42 项 `nullable_elvis::` 既有测试在相同生产代码下已通过。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（43.25s）；`elvis.rs` 989 行、`elvis/position.rs` 753 行、`nullable_elvis_extended.rs` 263 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
