# SPEC-1177：`Result` 接纳可空 Copyable `value class?` 与 `enum class?` 的 `Ok` 载荷

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `Result<T?, E>` 中可空 Copyable 名义类型（`value class?`、`enum class?`）`Ok` 载荷准入与分支匹配时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1145-batch@027603502`（接续 SPEC-1149） |
| 所属 Phase | 4、5 |
| 路线图 | [N08](../../roadmap/by-stage.md)、[N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |

## 范围

1. 在 `ssa/refine/subset/tagged.rs` 中将 `non_generic_value` 提前并扩展 `Result` 的 `nullable_success` 准入，使 `Ok` 载荷接纳满足 `value_class_seen` 的非泛型 Copyable `value class?` 及满足 `copyable_enum_type_seen` 的 Copyable `enum class?`。
2. 在 `result_payload_composition.rs` 中补充 `Result<Score?, Int>` 与 `Result<Color?, Int>` 结合 `when (r.success)` 多分支等值匹配的双入口原生回归测试。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [result_payload_composition](../../../crates/lang-cli/tests/native_cli/result_payload_composition.rs) | 6 项全部通过（含新增 `result_with_nullable_copyable_value_class_and_enum_ok_runs_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | 0 警告通过（27.87s）；修改文件 `tagged.rs` 544 行、`result_payload_composition.rs` 281 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
