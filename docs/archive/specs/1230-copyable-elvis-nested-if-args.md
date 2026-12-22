# SPEC-1230：Copyable Elvis 二元运算、构造与标量实参准入嵌套纯 `if` 表达式

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 回退中嵌套纯条件 `if` 表达式的准入规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch13@be866e5d1` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/fallback.rs`（前序重构 `be866e5d1` 已自 `position.rs` 拆出）中，将 `copyable_if_fallback` 接入 `copyable_construction_fallback`、`pure_scalar_binary_fallback` 的 `is_pure_operand` 及 `pure_scalar_argument` 三处。
2. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `copyable_elvis_nested_if_in_binary_and_ctor_runs_on_both_entries`（覆盖 `x ?: ((if (b) 1 else 2) + a)` 与 `p ?: Point(if (b) a else 0, 1)`，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **53/53 通过**（22.43s，含新增 `copyable_elvis_nested_if_in_binary_and_ctor_runs_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（34.12s）；`elvis.rs` 989 行、`position.rs` 464 行、`fallback.rs` 527 行、`nullable_elvis_extended.rs` 548 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
