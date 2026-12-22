# SPEC-1227：Copyable Elvis 二元运算回退准入枚举与值类判等

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 右侧 `==` / `!=` 判等回退准入规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch13@6451755d5` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 的 `pure_scalar_binary_fallback` 中新增 `is_pure_nominal_eq`，在结果类型为 `Boolean` 且运算符为 `==` 或 `!=` 时，准入两侧均为同一 Copyable `EnumClass` 或 `ValueClass` 类型、且为具名读取 / `copyable_construction_fallback` / `copyable_field_projection_fallback` 的纯表达式操作数。
2. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `copyable_elvis_nominal_eq_fallback_runs_on_both_entries`（覆盖 `x ?: (a == b)`、`x ?: (a != Color.Blue)` 与 `value class Id` 的 `x ?: (a == b)`，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **50/50 通过**（17.17s，含新增 `copyable_elvis_nominal_eq_fallback_runs_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（24.79s）；`elvis.rs` 985 行、`elvis/position.rs` 899 行、`nullable_elvis_extended.rs` 482 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
