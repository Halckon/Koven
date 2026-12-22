# SPEC-1224：Copyable Elvis 构造回退准入纯表达式实参

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 右侧值类/枚举构造回退实参准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch13@98a806f53` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 的 `copyable_construction_fallback` 中放宽 `simple_copyable` 实参准入：除 Copyable 字面量与具名读取外，新增带符号字面量、`boolean_not_fallback`、`pure_scalar_binary_fallback`、`copyable_field_projection_fallback` 及不借用类根参数的纯标量直接顶层调用临时值（`super::copyable_call_temporary(..., false)`）。
2. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `copyable_elvis_construction_with_pure_expr_args_runs_on_both_entries`（覆盖 `p ?: Point(a + 1, b)`、`p ?: Point(h.n, inc(a))`、`f ?: FlagBox(!raw)` 与缺值短路行为，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 目标原生双入口测试 | `cargo test -p lang-cli --test native_cli nullable_elvis_extended::copyable_elvis_construction_with_pure_expr_args_runs_on_both_entries` | **1/1 通过**（1.82s）；其余 46/46 `nullable_elvis` 测试在相同生产代码上于前一步通过（17.12s）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（24.22s）；`elvis.rs` 992 行、`elvis/position.rs` 838 行、`nullable_elvis_extended.rs` 391 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
