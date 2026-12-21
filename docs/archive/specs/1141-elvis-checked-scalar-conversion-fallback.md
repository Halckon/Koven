# SPEC-1141：Copyable Elvis 右侧准入非空受检标量转换调用

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 Copyable Elvis 右侧非空受检标量转换回退准入时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-round4`，`main@0797d6b84` |
| 路线图 | [L20](../../roadmap/by-stage.md) |
| 所属 Phase | 4、5 |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 09](../../guide/09-nullability-errors.md) |
| 前置 | [SPEC-1060](1060-v1-nullable-conversion-elvis.md) |

## 背景与目标

`300.toByteOrNull() ?: 7.toByte()`、`100000.toShortOrNull() ?: 7.toShort()`、`300.toUByteOrNull() ?: 7.toUByte()` 等组合在 `refine/elvis.rs` 中因右侧为 `integer_operation`（非普通声明调用 `UnitCallTarget::Declaration`）而被拒绝为 `UnsupportedNode`。

## 实现摘要

- `crates/lang-codegen/src/ssa/refine/elvis.rs`：在 `copyable_value_join` 的 `Expression::Call` 分支中，当 `scalar_fallback && scalar` 且右侧为非可空 `integer_operation`、接收者（及可选实参）均为可落通的字面量或名称读取时准入。
- `crates/lang-cli/tests/native_cli/checked_integer_conversion.rs`：新增 `or_null_conversion_elvis_accepts_checked_scalar_conversion_fallbacks` 双入口原生回归（覆盖 `toByte`、`toShort`、`toUByte`、`toUShort`、`getOrNull` 与 `checkedPlus` 组合）。

## 验证

- `cargo test -p lang-cli --test native_cli checked_integer_conversion`：5/5 通过（单文件与 `--project` 双入口）。
- `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings`：0 warnings。
