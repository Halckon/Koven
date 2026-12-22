# SPEC-1222：Copyable Elvis 二元运算回退准入纯标量调用临时值操作数

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 右侧纯标量二元运算回退的调用操作数准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch13@4a8eef2b2` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 的 `pure_scalar_binary_fallback` 的 `is_pure_operand` 中，新增 `Expression::Call` 分支并复用 `super::copyable_call_temporary(inputs, root, root, ty, false)`（与 `nested_scalar_source` 规则一致，禁止借用类根参数，仅准入纯标量直接顶层调用临时值）。
2. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `copyable_elvis_scalar_call_in_binary_fallback_runs_on_both_entries`（覆盖 `x ?: (scale(a) + 1)`、`x ?: (check(a) && a < 10)` 与缺值短路行为，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **45/45 通过**（31.14s，含新增 `copyable_elvis_scalar_call_in_binary_fallback_runs_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（56.98s）；`elvis.rs` 989 行、`elvis/position.rs` 766 行、`nullable_elvis_extended.rs` 325 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
