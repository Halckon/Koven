# SPEC-1184：`Result` 可空标量错误载荷的 `?` 传播

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `Result<T, E?>` 后缀 `?` 错误传播准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1148-batch@658052e89`（接续 SPEC-1148） |
| 所属 Phase | 4、5 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/postfix.rs` 的 `result_propagation_descriptor` 中新增 `nullable_scalar_error`，允许内建标量的可空错误载荷（如 `Int?`、`Boolean?`、`Long?`）进行 `?` 传播，解除 `L0165`。
2. 在 `crates/lang-codegen/src/ssa/refine/subset/tagged.rs` 的 `copyable_enum_type_seen` 中新增 `nullable_result_error`，放行 `Result` 的 `Err` 变体携带 `nullable_scalar_inner` 的可空包装。
3. 在 `crates/lang-cli/tests/native_cli/result_payload_composition.rs` 中新增 `result_nullable_scalar_error_propagates_on_both_entries`，覆盖 `Result<Int, Int?>` 与 `Result<Unit, Boolean?>` 的 `Ok`、`Err(null)`、`Err(value)` 三条传播与 Elvis 读取路径。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [result_payload_composition](../../../crates/lang-cli/tests/native_cli/result_payload_composition.rs) | **6/6 通过**（5.20s，含新测 `result_nullable_scalar_error_propagates_on_both_entries`，单文件与项目双入口）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（56.23s）；`postfix.rs` 444 行、`tagged.rs` 551 行、`result_payload_composition.rs` 272 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
