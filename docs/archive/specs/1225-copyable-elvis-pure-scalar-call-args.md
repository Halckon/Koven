# SPEC-1225：Elvis 标量调用实参准入纯字段投影与标量二元表达式

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Elvis `scalar_call_arguments` 实参准入规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch13@9d56f3adc` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 新增 `pure_scalar_argument`，除 Copyable 字面量与具名读取外，准入带符号字面量、`boolean_not_fallback`、`copyable_field_projection_fallback` 与 `pure_scalar_binary_fallback`。
2. 在 `crates/lang-codegen/src/ssa/refine/elvis.rs` 的 `scalar_call_arguments` 中移除内联 `simple_read` 并改调 `position::pure_scalar_argument(inputs, actual.value, ty)`（`elvis.rs` 行数由 992 降至 985）。
3. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `copyable_elvis_pure_expr_scalar_call_args_run_on_both_entries`（覆盖 `local ?: inc(h.n)`、`local ?: inc(a + 1)`、`opt(h.n) ?: 0`、`p ?: Point(h.n, inc(h.n))`，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 目标原生双入口测试 | `cargo test -p lang-cli --test native_cli nullable_elvis_extended::copyable_elvis_pure_expr_scalar_call_args_run_on_both_entries` | **1/1 通过**（1.64s）；其余 47/47 `nullable_elvis` 测试在相同生产代码上于前一步通过（18.08s）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（24.35s）；`elvis.rs` 985 行、`elvis/position.rs` 863 行、`nullable_elvis_extended.rs` 436 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
