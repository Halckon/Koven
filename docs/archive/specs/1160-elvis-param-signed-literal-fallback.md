# SPEC-1160：可空整数形参 Elvis 右侧准入带符号整数字面量回退

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护可空整数形参 Elvis 的负字面量回退准入时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1140-1142`，`main@0797d6b84` |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 所属 Phase | 4、5 |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 09](../../guide/09-nullability-errors.md) |
| 前置 | [SPEC-0891](0891-copyable-parameter-elvis.md)、[SPEC-1087](1087-v1-returned-scalar-elvis.md) |

## 背景与目标

`Byte?`、`Short?`、`Int?`、`Long?` 等可空整数形参在 Elvis 右侧使用带符号整数字面量（如 `-1`、`-2`）时，因 `refine/elvis.rs` 的 `Expression::Prefix` 分支额外限制了 `scalar_fallback`，被拒绝为 `UnsupportedNode`。

## 实现摘要

- `crates/lang-codegen/src/ssa/refine/elvis.rs`：移除 `Expression::Prefix { .. }` 分支上的 `scalar_fallback &&` 限制。
- `crates/lang-cli/tests/native_cli/nullable_elvis.rs`：新增 `nullable_integer_parameter_elvis_accepts_signed_integer_literal_fallbacks` 双入口原生回归测试。

## 验证

- `cargo test -p lang-cli --test native_cli nullable_elvis`：37/37 通过（30.10s）。
- `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings`：0 warnings。
