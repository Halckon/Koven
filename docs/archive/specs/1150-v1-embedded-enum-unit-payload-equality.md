# SPEC-1150：值类内嵌 Copyable `enum class` 的 `Unit` 载荷相等与 `Equatable`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护值类内嵌 Copyable `enum class` 的 `Unit` 载荷相等性或 `Equatable` 约束准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@ff22b4509`（`feature/v1-1148-batch`，接续 SPEC-1149） |
| 所属 Phase | 4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 的 `supports_structural_capability` 中，允许 `PayloadContext::EmbeddedEnum` 在 `*copyable_equality` 下接受 `BuiltinType::Unit` 载荷，解除值类内嵌含 `Unit` 载荷枚举在 `<T: Equatable>` 处的 `L0161` 限制（代码生成层已由 SPEC-1148 跳过 `ValueEquality::Always` 字段）。
2. 在 `crates/lang-cli/tests/native_cli/value_class_equality.rs` 中新增 `value_class_embedded_enum_equality_compares_unit_payloads`，覆盖 `HasUnit(u: Unit)` 与 `Pair(u: Unit, code: Int)` 内嵌于 `value class BoxU` 时的直接相等、泛型 `Equatable` 相等、变体标签与兄弟字段区分。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [value_class_equality](../../../crates/lang-cli/tests/native_cli/value_class_equality.rs) | 新增 `value_class_embedded_enum_equality_compares_unit_payloads` **1/1 通过**（3.58s，单文件与项目双入口）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 41s）；`hashability.rs` 537 行、`value_class_equality.rs` 645 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
