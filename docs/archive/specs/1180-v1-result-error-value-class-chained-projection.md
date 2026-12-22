# SPEC-1180：`Result` 的 `Err` 非泛型 Copyable `value class` 载荷链式标量字段投影

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `Result<T, E>` 中 `r.error.field` 链式字段投影准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1145-batch@320fb3fed`（接续 SPEC-1152） |
| 所属 Phase | 4、5 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/display.rs` 中将 `owned_local_result_success_value_class_with` 重构为 `owned_local_result_value_class_with`，新增 `owned_local_result_error_value_class` 并允许 `ActiveLocalValueWithInactiveString` 在 `ResultCaseScope::Err` 分支下校验非活跃 `Ok` 侧 `String`。
2. 在 `crates/lang-codegen/src/ssa/refine/subset/field/value_class.rs` 的 `selected_result_value_field` 中接入 `owned_local_result_error_value_class`，放行 `Result<T, ErrInfo>`（含 `Result<String, ErrInfo>`、`Result<Double, ErrInfo>`、`Result<Unit, ErrInfo>`）在 `is Err` 分支下直接执行 `r.error.code` / `r.error.sub` 链式标量字段读取。
3. 在 `crates/lang-cli/tests/native_cli/result_payload_composition.rs` 中补充并更新双入口原生回归测试：`result_string_with_copyable_value_class_error_propagates_on_both_entries`（覆盖 `Result<String, ErrInfo>` 的 `?` 传播与直接 `a.error.code:a.error.sub`）与 `result_error_value_class_chained_projection_runs_on_both_entries`（覆盖 `Result<Double, ErrInfo>` 与 `Result<Unit, ErrInfo>` 的直接链式字段读取）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [result_payload_composition](../../../crates/lang-cli/tests/native_cli/result_payload_composition.rs) | 首轮 9/10 通过（新测试第 13 行 `println(a.success)` 触发 `L0084`），改为 `println("${a.success}")` 后重跑 `result_error_value_class_chained_projection_runs_on_both_entries` 1/1 通过，合计 10/10 通过（单文件与项目双入口）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | 0 警告通过（28.44s）；`display.rs` 612 行、`value_class.rs` 322 行、`result_payload_composition.rs` 383 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
