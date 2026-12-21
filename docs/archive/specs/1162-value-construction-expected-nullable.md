# SPEC-1162：值类构造清理外层 expected_nullable 防止内层 null 实参污染

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护 value_construction 与 expected_nullable 传播边界时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1140-1142`，`main@0797d6b84` |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 所属 Phase | 4、5 |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md) |
| 前置 | [SPEC-0931](0931-safe-member.md)、[SPEC-1112](1112-v1-temporary-nullable-value-field.md) |

## 背景与目标

在可空外层值类标注下构造含可空内层字段的值类（`val o2: Outer? = Outer(null)`）时，`value_construction` 未清除 `self.expected_nullable`，导致外层 `Outer?` 类型泄漏给内层 `null` 实参，在 lowering 阶段报 `InvalidModel`。

## 实现摘要

- `crates/lang-codegen/src/ssa/refine/build/value.rs`：在 `value_construction` 对每个构造实参调用 `required_element` 前保存并清除 `self.expected_nullable`，完成后立即恢复（对齐 `value_projection` 的既有做法）。
- `crates/lang-cli/tests/native_cli/safe_member.rs`：新增 `nullable_value_class_annotation_preserves_inner_null_argument_type` 双入口原生回归测试。

## 验证

- `cargo test -p lang-cli --test native_cli safe_member`：27/27 通过（20.51s）。
- `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings`：0 warnings。
