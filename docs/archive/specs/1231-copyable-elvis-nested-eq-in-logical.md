# SPEC-1231：Copyable Elvis 逻辑回退准入嵌套 `String` / 枚举 / 值类判等

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 逻辑二元运算中嵌套 `==` / `!=` 判等准入规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch13@20417c180` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs` 中将判等校验提取为模块内辅助函数 `is_pure_nominal_or_string_eq`，并在 `pure_scalar_binary_fallback` 的 `is_pure_operand` 递归 `Expression::Binary` 分支中复用，以支持 `&&` / `||` 逻辑组合内嵌 `String` / `EnumClass` / `ValueClass` 的 `==` / `!=` 比较。
2. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `copyable_elvis_nested_nominal_and_string_eq_in_logical_runs_on_both_entries`（覆盖 `x ?: (a == b && flag)` 与 `x ?: (c == Color.Red || flag)`，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **54/54 通过**（27.23s，含新增 `copyable_elvis_nested_nominal_and_string_eq_in_logical_runs_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（34.52s）；`elvis.rs` 989 行、`position.rs` 464 行、`fallback.rs` 537 行、`nullable_elvis_extended.rs` 572 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
