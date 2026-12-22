# SPEC-1223：Copyable Elvis 右侧准入纯字段投影回退及二元运算字段操作数

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 右侧字段投影回退或二元运算字段操作数准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-n03-batch13@b0f6b6ae6` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/elvis/position.rs` 新增 `copyable_field_projection_fallback`，准入接收者为具名读取或递归纯字段投影、且整条投影链路均 fall-through 的 Copyable 字段投影（如 `h.n`、`o.inner.n`），并在 `pure_scalar_binary_fallback` 的 `is_pure_operand` 中复用该校验以支持 `h.n + 1` 等标量二元运算操作数。
2. 在 `crates/lang-codegen/src/ssa/refine/elvis.rs` 的 `copyable_value_join` 中将 `position::copyable_field_projection_fallback` 接入 `Expression::Member` 分支。
3. 在 `crates/lang-cli/tests/native_cli/nullable_elvis_extended.rs` 新增 `copyable_elvis_field_projection_fallback_runs_on_both_entries`（覆盖 `x ?: h.n`、`x ?: o.inner.n`、`x ?: (h.n + 1)`，单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli nullable_elvis` | **46/46 通过**（15.73s，含新增 `copyable_elvis_field_projection_fallback_runs_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（26.08s）；`elvis.rs` 992 行、`elvis/position.rs` 816 行、`nullable_elvis_extended.rs` 351 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或远端 Linux CI / ASan / LSan。
