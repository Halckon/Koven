# SPEC-1161：可空标量形参 Elvis 右侧准入非空受检标量转换回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护可空标量形参 Elvis 的受检标量转换回退准入时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1140-1142`，`main@0797d6b84` |
| 路线图 | [L20](../../roadmap/by-stage.md)、[N03](../../roadmap/by-stage.md) |
| 所属 Phase | 4、5 |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 09](../../guide/09-nullability-errors.md) |
| 前置 | [SPEC-1158](1158-elvis-checked-scalar-conversion-fallback.md) |

## 背景与目标

可空标量形参在 Elvis 右侧使用纯非空 `integer_operation`（如 `b.toInt()`、`d.toInt()`、`b.toLong()`、`b.toShort()`）时，因 `refine/elvis.rs` 额外限制了 `scalar_fallback`，被拒绝为 `UnsupportedNode`。

## 实现摘要

- `crates/lang-codegen/src/ssa/refine/elvis.rs`：移除 `integer_operation` 右侧回退分支上的 `scalar_fallback &&` 限制，保留接收者/可选实参为字面量或名称读取的检查。
- `crates/lang-cli/tests/native_cli/checked_integer_conversion.rs`：新增 `nullable_scalar_parameter_elvis_accepts_checked_scalar_conversion_fallbacks` 双入口原生回归测试。

## 验证

- `cargo test -p lang-cli --test native_cli checked_integer_conversion`：6/6 通过（14.51s）。
- `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings`：0 warnings。
