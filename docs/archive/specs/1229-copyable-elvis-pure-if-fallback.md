# SPEC-1229：Copyable Elvis 右侧准入纯条件 `if` 表达式回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 右侧条件表达式回退准入规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch13@e03147ea8` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 新增 `copyable_if_fallback`，准入条件为 fall-through 的纯 `Boolean` 表达式（复用 `pure_scalar_argument`）、两个分支均为单表达式且为 `pure_scalar_argument` 或递归 `copyable_if_fallback` 的 Copyable `if ... else ...` 回退。
2. 在 `crates/lang-codegen/src/ssa/refine/elvis.rs` 的 `copyable_value_join` 中接入 `Expression::If` 分支调用 `position::copyable_if_fallback`。
3. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `copyable_elvis_pure_if_fallback_runs_on_both_entries`（覆盖 `x ?: if (b) 1 else 2`、`x ?: if (b) (a + 1) else (a - 1)`、`local ?: if (b && a > 0) a * 2 else -1`，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **52/52 通过**（21.65s，含新增 `copyable_elvis_pure_if_fallback_runs_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（31.40s）；`elvis.rs` 988 行、`elvis/position.rs` 970 行、`nullable_elvis_extended.rs` 525 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
