# SPEC-1182：Copyable `enum class` 直接 `IntRange` / `LongRange` 载荷的结构相等与 `Equatable`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable `enum class` 直接 Range 载荷相等性或 `Equatable` 约束准入时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1145-batch@101029c30`（接续 SPEC-1155） |
| 所属 Phase | 4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 的 `supports_structural_capability` 中，允许 `PayloadContext::Enum` 在 `*copyable_equality` 下接受直接 `BuiltinType::IntRange | BuiltinType::LongRange` 载荷。
2. 在 `crates/lang-codegen/src/ssa/refine/value_equality.rs` 的 `enum_payload` 中将筛选范围从 `Self::Scalar` 扩至 `Self::Scalar | Self::Range`，复用既有的 `ROp::IntegerRangeEqual` 规范化区间比较。
3. 在 `crates/lang-codegen/src/ssa/refine/subset/tagged.rs` 的 `copyable_enum_type_seen` 中放行 `self.range_type(payload)`。
4. 在 `crates/lang-cli/tests/native_cli/value_class_equality.rs` 中新增 `copyable_enum_equality_compares_direct_range_payloads`，覆盖 `1..3 == 1..<4`、空 `LongRange` 归一化、不等区间与跨变体判定。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [value_class_equality](../../../crates/lang-cli/tests/native_cli/value_class_equality.rs) | 新增 `copyable_enum_equality_compares_direct_range_payloads` **1/1 通过**（单文件与项目双入口，2.67s）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 14s）；`hashability.rs` 542 行、`value_equality.rs` 215 行、`tagged.rs` 550 行、`value_class_equality.rs` 638 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
