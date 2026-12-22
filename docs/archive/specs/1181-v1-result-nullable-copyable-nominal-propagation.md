# SPEC-1181：`Result` 携带可空 Copyable `value class` / `enum class` 成功载荷的 `?` 传播

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `Result<T?, E>` 后缀 `?` 错误传播准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1145-batch@f26e70084`（接续 SPEC-1153） |
| 所属 Phase | 4、5 |
| 路线图 | [N08](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker/postfix.rs` 的 `result_propagation_descriptor` 中新增 `nullable_copyable_nominal_success`，对齐 SPEC-1150 在 codegen 侧已放行的 `Result<T?, E>` 范围（非泛型 Copyable `value class` 或 `enum class` 的可空成功载荷），解除 `?` 传播报 `L0165`。
2. 在 `crates/lang-cli/tests/native_cli/result_payload_composition.rs` 中新增 `result_nullable_copyable_nominal_propagates_and_safe_calls_on_both_entries`，覆盖 `Result<Pair?, Int>` 经过 `findPair(k)?` 与 `p?.x ?: -1` 在 `Ok(Pair)`、`Ok(null)`、`Err(9)` 三条路径下的双入口原生执行。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [result_payload_composition](../../../crates/lang-cli/tests/native_cli/result_payload_composition.rs) | 新增 `result_nullable_copyable_nominal_propagates_and_safe_calls_on_both_entries` 1/1 通过（单文件与项目双入口）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-cli --tests -- -D warnings` | 0 警告通过（55.90s）；`postfix.rs` 457 行、`result_payload_composition.rs` 409 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
