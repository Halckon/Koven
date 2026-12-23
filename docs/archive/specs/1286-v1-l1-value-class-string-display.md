# SPEC-1286：L1 值类 `String` 字段直接插值与泛型 `Display` 特化

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 `value class` 内 `String` 字段插值与泛型 `Box<T : Display>` 特化为 `String` 时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `origin/main@b51280838` |
| 代码提交 | `cee59741a` |
| 所属 Phase | 3、4、5 |
| 路线图 | [L1](../../roadmap/by-stage.md) |
| 规范 | [Guide 03](../../guide/03-types-generics.md)、[Guide 04](../../guide/04-expressions-operators.md) |

## 范围

1. 在 `crates/lang-codegen/src/ssa/refine/field_operand.rs` 的 `interpolated_class_string_field_inner` 中，放宽名义类型判定至 `NominalKind::Class | NominalKind::ValueClass`。
2. 在 `crates/lang-codegen/src/ssa/refine/subset/callable.rs` 新增 `interpolated_value_class_string_field`，复用既有 `ROp::SharedFieldLoan` 校验 `value class` 借用/局部接收者上的 `String` 字段投影。
3. 在 `crates/lang-codegen/src/ssa/refine/subset/expression.rs` 与 `crates/lang-codegen/src/ssa/refine/build/interpolation.rs` 移除对 `UnitDisplayTarget::Builtin(BuiltinType::String)` 的过窄限制（允许 `UnitDisplayTarget::Requirement(_)` 特化为 `BuiltinType::String` 的泛型字段），并消除 `clippy::nonminimal_bool`。
4. 在 `crates/lang-cli/tests/native_cli/display_interpolation.rs` 新增 `value_class_string_field_interpolation_and_generic_display_on_both_entries`，覆盖 `SBox.v` 直接插值、`SBox.toString()`（隐式 `v` 与显式 `this.v`）、以及泛型 `Box<T : Display>` 在 `String` 与 `Int` 上的 `show` 调用（单文件与项目双入口）。

## 验收

| 验收项 | 测试目标 | 实际结果 |
|---|---|---|
| 原生双入口执行 | `cargo test -p lang-cli --test native_cli display_interpolation` | **10/10 通过**（9.90s，含新增 `value_class_string_field_interpolation_and_generic_display_on_both_entries`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 警告通过**（37.30s）；`field_operand.rs` 251 行、`subset/callable.rs` 928 行、`subset/expression.rs` 962 行、`build/interpolation.rs` 402 行、`display_interpolation.rs` 212 行（均 ≤ 1000 行）。 |

本机 macOS arm64、LLVM 21.1.8。布尔表达式等价简化后未重跑 `display_interpolation`；未运行全仓测试或远端 Linux CI / ASan / LSan。
