# SPEC-1216：`Result` 可空 `Unit` 载荷的 `?` 传播

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `Result<Unit?, E>` 与 `Result<T, Unit?>` 的 `?` 传播准入与 `subset/tagged.rs` 载荷检查时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@ff22b4509`（`feature/v1-1148-batch`，接续 SPEC-1215） |
| 所属 Phase | 4、5 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/postfix.rs` 的 `result_propagation_descriptor` 中：
   - 将 `nullable_scalar_error` 扩展为同时接纳 `BuiltinType::Unit`（放行 `Result<Int, Unit?>` 等可空 `Unit` 错误载荷）；
   - 将 `nullable_unit_with_int_or_string_error` 替换为 `nullable_unit_success`，在 `error_type` 满足 `builtin_payload(error_type) || nullable_scalar_error` 时放行 `Unit?` 成功载荷（如 `Result<Unit?, Boolean?>`、`Result<Unit?, Int?>`）。
2. 在 `crates/lang-codegen/src/ssa/refine/subset/tagged.rs` 的 `copyable_enum_type_seen` 中同步放行 `nullable_error` 内的 `Unit?`，并允许 `nullable_success` 中的 `Unit?` 与标量/可空标量/`Unit` 错误载荷组合。
3. 在 `crates/lang-cli/tests/native_cli/result_payload_composition.rs` 中新增 `result_nullable_unit_payloads_propagate_on_both_entries`，覆盖 `Result<Int, Unit?>`、`Result<Unit?, Boolean?>` 与 `Result<Unit?, Int?>` 的 `?` 传播（其中 `Unit?` 成功值使用显式 `val present: Unit? = noop()` 构造；直接写 `Ok(noop())` 隐式提升 `Unit -> Unit?` 的既有限制仍待单独处理）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [result_payload_composition](../../../crates/lang-cli/tests/native_cli/result_payload_composition.rs) | 全套 **7/7 通过**（5.50s，含新增 `result_nullable_unit_payloads_propagate_on_both_entries`，单文件与项目双入口）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 42s）；`postfix.rs` 441 行、`subset/tagged.rs` 565 行、`result_payload_composition.rs` 324 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
