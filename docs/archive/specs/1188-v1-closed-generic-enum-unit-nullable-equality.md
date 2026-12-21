# SPEC-1188：闭合泛型 Copyable `enum class` 的 `Unit` 与可空标量/浮点载荷 `Equatable`

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护闭合泛型 Copyable `enum class` 的 `Unit` 或可空标量/浮点载荷 `Equatable` 准入与值类内嵌时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@ff22b4509`（`feature/v1-1148-batch`，接续 SPEC-1152） |
| 所属 Phase | 4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md) |

## 范围

1. 在 `crates/lang-frontend/src/type_checking/compilation_unit/hashability.rs` 的闭合泛型枚举分支中，于 `*copyable_equality` 下放行 `nullable_scalar_payload(actual)` 与 `BuiltinType::Unit`（对齐 `SPEC-1148`、`SPEC-1150`、`SPEC-1152` 已打通的 codegen `value_equality.rs` / `subset/tagged.rs` 路径）。
2. 在 `crates/lang-cli/tests/native_cli/value_class_equality.rs` 中新增 `closed_generic_enum_equality_supports_unit_and_nullable_scalar_float_payloads`，覆盖 `Opt<Double?>`（`-0.0 == 0.0`、`null == null`、`NaN != NaN`、变体区分）、`Opt<Unit>`、`Opt<Int?>` 及具名闭合值类内嵌 `WrapDouble` / `WrapUnit` 的直接与泛型 `<T: Equatable>` 比较。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `native_cli` 的 [value_class_equality](../../../crates/lang-cli/tests/native_cli/value_class_equality.rs) | 新增 `closed_generic_enum_equality_supports_unit_and_nullable_scalar_float_payloads` **1/1 通过**（3.56s，单文件与项目双入口）。 |
| 静态检查 | `cargo clippy -p lang-frontend -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（1m 19s）；`hashability.rs` 555 行、`value_class_equality.rs` 725 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。未运行全仓测试或 Linux ASan/LSan 门禁。
