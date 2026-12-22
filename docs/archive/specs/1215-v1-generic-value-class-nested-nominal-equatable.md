# SPEC-1215：泛型 `value class` 嵌套 nominal 字段的 `Equatable` 准入与运行时布局

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护泛型 `value class` 嵌套单参 `enum class`/`value class` 字段（含可空形态）的 `Equatable` 准入与运行时字段布局时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@ff22b4509`（`feature/v1-1148-batch`，接续 SPEC-1214） |
| 所属 Phase | 4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 中将工作队列元素扩展为 `WorkItem::{Type(UnitTypeId), Nominal(DeclarationId, Vec<UnitTypeId>, bool)}`，使泛型 `value class` 字段模板中的嵌套泛型 `Nominal` 与 `*copyable_equality` 下的可空嵌套 `Nominal`（如 `Wrap<T>(val opt: Opt<T>)`、`WrapOpt<T>(val opt: Opt<T>?)`、`Outer<T>(val wrap: Wrap<T>)`）在代入具体类型实参后递归检查。
2. 在 `crates/lang-frontend/src/type_checking/compilation_unit/bodies/checker.rs` 的 `materialize_runtime_field_layouts` 中，为带类型实参的 `NominalKind::ValueClass` 物化 exact `UnitRuntimeFieldLayoutDescriptor`。
3. 在 `crates/lang-codegen/src/ssa/unit_plan/runtime_layout.rs` 中放行 `owner.kind() == NominalKind::ValueClass` 的单参嵌套 `ValueClass`/`EnumClass`（含 `*copyable_equality` 可空嵌套 nominal）字段 recipe。
4. 在 `crates/lang-cli/tests/native_cli/value_class_equality.rs` 中新增 `generic_value_class_nested_nominal_fields_satisfy_equatable`，覆盖 `Wrap<Double?>`、`Wrap<Unit>`、`WrapOpt<Int?>` 与 `Outer<Double?>` 在 `<T: Equatable>` 下的直接与泛型比较。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [value_class_equality](../../../crates/lang-cli/tests/native_cli/value_class_equality.rs) | `generic_value_class_nested_nominal_fields_satisfy_equatable` **1/1 通过**（3.05s）；全套 `value_class_equality` **26/26 通过**（25.12s，单文件与项目双入口）。 |
| 前端布局边界测试 | `lang-frontend` 的 `unit_generic_body_stops_growing_exact_delegation_cycles` | **通过**。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 34s）；`hashability.rs` 619 行、`checker.rs` 964 行、`runtime_layout.rs` 932 行、`value_class_equality.rs` 805 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
