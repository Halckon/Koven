# SPEC-1148：Copyable `enum class` 的 `Unit` 载荷结构相等与 `Equatable`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable `enum class` 的 `Unit` 载荷相等性或 `Equatable` 约束准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@ff22b4509`（PR #942 之后的新分支 `feature/v1-1148-batch`） |
| 所属 Phase | 4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 的 `supports_structural_capability` 中，允许 `PayloadContext::Enum` 在 `*copyable_equality` 下接受 `BuiltinType::Unit` 载荷，解除泛型 `<T: Equatable>` 调用的 `L0161` 限制。
2. 在 `crates/lang-codegen/src/ssa/refine/value_equality.rs` 的 `enum_payload` 中将筛选范围从 `Self::Scalar` 扩至 `Self::Scalar | Self::Always`。
3. 在 `crates/lang-codegen/src/ssa/refine/build/value.rs` 的 `branch_enum_equality` 中跳过 `ValueEquality::Always` 字段（并在变体仅有 `Unit` 载荷时跳过 `tagged_payload_place`），避免读取空 `Unit` 载荷槽位。
4. 在 `crates/lang-cli/tests/native_cli/value_class_equality.rs` 中新增 `copyable_enum_equality_compares_unit_payloads`，覆盖 `HasUnit(u: Unit)` 与 `Pair(u: Unit, code: Int)` 的直接相等、泛型 `Equatable` 相等及跨变体判定。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [value_class_equality](../../../crates/lang-cli/tests/native_cli/value_class_equality.rs) | 新增 `copyable_enum_equality_compares_unit_payloads` **1/1 通过**（4.03s，单文件与项目双入口）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（2m 57s）；`hashability.rs` 535 行、`value_equality.rs` 207 行、`build/value.rs` 748 行、`value_class_equality.rs` 619 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
