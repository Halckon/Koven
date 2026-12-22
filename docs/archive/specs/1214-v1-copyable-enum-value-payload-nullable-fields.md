# SPEC-1214：Copyable `enum class` 值类载荷的可空标量与浮点字段相等与 `Equatable`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable `enum class` 的非泛型值类载荷及其可空标量/浮点字段相等性与 `Equatable` 准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@ff22b4509`（`feature/v1-1148-batch`，接续 SPEC-1153） |
| 所属 Phase | 4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 的 `PayloadContext::Enum | PayloadContext::EmbeddedEnum` 非泛型 `ValueClass` 分支中，于 `*copyable_equality` 下允许字段为可空标量或可空浮点（遵循与非空浮点相同的 `embedded || *floating_enum_payload` 规则）。
2. 在 `crates/lang-codegen/src/ssa/refine/value_equality.rs` 的 `enum_payload` 非泛型 `ValueClass` 分支中，允许 `UnitTypeKind::Nullable(inner)`（内层为 `ValueEquality::Scalar`）并生成 `ValueEquality::Nullable(inner, Box::new(inner_plan))`。
3. 在 `crates/lang-codegen/src/ssa/refine/subset/tagged.rs` 的 `copyable_enum_value_payload` 中放行内层满足 `nullable_scalar_inner` 的字段。
4. 在 `crates/lang-cli/tests/native_cli/value_class_equality.rs` 中新增 `copyable_enum_value_class_payload_supports_nullable_scalar_and_float_fields`，覆盖 `Reading(x: Double?, tag: Int?, span: IntRange)` 作为 `Ev` 载荷及值类内嵌 `BoxEv` 的直接与 `<T: Equatable>` 比较（`-0.0 == 0.0`、`null == null`、`NaN != NaN`、规范化区间与标签区分）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [value_class_equality](../../../crates/lang-cli/tests/native_cli/value_class_equality.rs) | 新增 `copyable_enum_value_class_payload_supports_nullable_scalar_and_float_fields` **1/1 通过**（3.54s，单文件与项目双入口）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 21s）；`hashability.rs` 566 行、`value_equality.rs` 230 行、`subset/tagged.rs` 561 行、`value_class_equality.rs` 755 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
