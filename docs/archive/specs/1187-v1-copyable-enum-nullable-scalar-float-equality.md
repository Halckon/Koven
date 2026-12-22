# SPEC-1187：Copyable `enum class` 的可空标量与浮点载荷结构相等与 `Equatable`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable `enum class` 的可空标量/浮点载荷相等性、内嵌值类字段或 `Equatable` 约束准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@ff22b4509`（`feature/v1-1148-batch`，接续 SPEC-1151） |
| 所属 Phase | 4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 的 `supports_structural_capability` 中新增 `nullable_scalar_payload`，并允许 `PayloadContext::Enum` / `PayloadContext::EmbeddedEnum` 在 `*copyable_equality` 下接受可空标量与可空浮点（`Float?`、`Double?`、`Int?` 等）载荷；同步在 `floating_enum_payload` 中接受可空标量/浮点载荷。
2. 在 `crates/lang-codegen/src/ssa/refine/value_equality.rs` 的 `inline_enum` 中对 `Nullable(inner)` 解包后判定 `has_float`，在 `enum_payload` 中返回 `ValueEquality::Nullable(inner, Box::new(Self::Scalar))`（复用 `build/value.rs` 既有 `ValueEquality::Nullable` 分支实现）。
3. 在 `crates/lang-codegen/src/ssa/refine/subset/tagged.rs` 的 `copyable_enum_type_seen` 中放行内层满足 `nullable_scalar_inner` 的可空标量/浮点载荷。
4. 在 `crates/lang-cli/tests/native_cli/value_class_equality.rs` 中新增 `copyable_enum_equality_compares_nullable_scalar_and_float_payloads`，覆盖 `OptF { Num(x: Double?), Single(y: Float?), Tag(n: Int?), Empty }` 的直接判等、泛型 `<T: Equatable>`、`-0.0 == 0.0`、`null == null`、`NaN != NaN`、跨变体与值类内嵌 `BoxOptF`。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [value_class_equality](../../../crates/lang-cli/tests/native_cli/value_class_equality.rs) | **23/23 通过**（30.54s，含新增测试及原有边界回归 `nested_enum_equality_preserves_existing_payload_and_expansion_boundaries`）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 31s）；`hashability.rs` 553 行、`value_equality.rs` 219 行、`subset/tagged.rs` 555 行、`value_class_equality.rs` 675 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。

> 注：已合并并保留 PR #945 原 `SPEC-1155` 的非浮点可空标量测试，实现统一采用本片支持浮点与非浮点的版本。
