# SPEC-1179：`Result` 非泛型 Copyable `value class` 错误载荷扩展至全部标量与 `Unit` 成功侧

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `Result<T, E>` 中非泛型 Copyable `value class` 错误载荷准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1145-batch@5e25103bf`（接续 SPEC-1151） |
| 所属 Phase | 4、5 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `ssa/refine/subset/tagged.rs` 中将 `Result` 的 `value_error` 成功侧准入从仅 `Int` 或非泛型 `value class` 扩展至 `nullable_scalar_inner`（全部整数、浮点、`Boolean`、`Char`）与 `Unit`。
2. 在 `result_payload_composition.rs` 中补充 `Result<Double, ErrInfo>`、`Result<Boolean, ErrInfo>`、`Result<Long, ErrInfo>` 与 `Result<Unit, ErrInfo>` 的双入口原生回归测试（`is Err` 分支内经 `val e = r.error` 读取字段；链式 `r.error.code` 仍待后续切片）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [result_payload_composition](../../../crates/lang-cli/tests/native_cli/result_payload_composition.rs) | 新增 `result_copyable_scalar_and_unit_with_value_class_error_run_on_both_entries` 通过（单文件与项目双入口）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | 0 警告通过（36.02s）；`tagged.rs` 544 行、`result_payload_composition.rs` 335 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
