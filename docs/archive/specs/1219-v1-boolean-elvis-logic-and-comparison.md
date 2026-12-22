# SPEC-1219：`Boolean?` Elvis 支持纯逻辑非、标量比较与逻辑与/或回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `Boolean?` Elvis 右侧纯布尔与标量比较回退准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@18935c3de`（`feature/v1-n04-batch10`） |
| 所属 Phase | 2、4 |
| 路线图 | [N03](../../roadmap/by-stage.md)、[L20](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 新增 `boolean_fallback`，在载荷类型为 `BuiltinType::Boolean` 时放行：顶层 `PrefixOperator::Not`（如 `a ?: !b`）、逻辑二元 `LogicalAnd` / `LogicalOr`（如 `a ?: (x >= 0 && x < limit)`）以及同类型纯标量比较 `Equal` / `NotEqual` / `Less` / `Greater` / `LessEqual` / `GreaterEqual`（如 `a ?: (x > 0)`），操作数限字面量、名称读取、括号分组、一元 `+/-`/`!` 及同类型算术/位运算表达式（深度上限 16，分组解包上限 64，`expression_falls_through == Some(true)`）。
2. 在 `crates/lang-codegen/src/ssa/refine/elvis.rs` 接入 `scalar && position::boolean_fallback(inputs, source, payload)`。
3. 在 `crates/lang-cli/tests/native_cli/elvis_value_delivery.rs` 新增 `nullable_boolean_elvis_supports_not_comparison_and_logical_fallbacks`（双入口 `super::assert_both_native_entries`）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生 CLI 回归 | `cargo test -p lang-cli --test native_cli elvis_value_delivery::` | **11/11 通过**（8.27s），含新增 `nullable_boolean_elvis_supports_not_comparison_and_logical_fallbacks`。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（37.29s，已清理 `position.rs` 第 361 行未使用 `BuiltinType` 导入）；改动文件 `elvis.rs` 987 行、`position.rs` 843 行、`elvis_value_delivery.rs` 395 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
