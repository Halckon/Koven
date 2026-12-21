# SPEC-1142：同步可变捕获回调支持可复制纯标量 value class 返回值与 fold 累加器

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护同步高阶回调独占捕获对可复制纯标量 value class 返回值与 fold 累加器的支持时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-round4`，`main@0797d6b84` |
| 路线图 | [N04、S3](../../roadmap/by-stage.md) |
| 所属 Phase | 4、5 |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md#mutating-closure)、[Guide 12](../../guide/12-collections-destructuring.md#回调合同) |
| 前置 | [SPEC-1140](1140-unit-return-synchronous-map.md) |

## 背景与目标

带独占捕获的同步高阶回调（尤其是 `fold`）此前仅允许标量基元或 `Unit` 作为返回值与累加器类型，导致 `xs.fold(Stats(0, 0)) { acc, x -> seen += 1; Stats(acc.sum + x, acc.cnt + 1) }` 在规划阶段即被拒绝。

## 实现摘要

- `crates/lang-codegen/src/ssa/unit_plan/callable_instances/scoped_borrowed.rs`：新增 `is_scalar_value_class`（递归检查可复制 `value class` 的非空字段均为标量基元或同类 `value class`，带环检测），并在非 `List` 初始化器路径上放行 `worker_return` 与回调 `return_type`。
- `crates/lang-codegen/src/ssa/unit_plan/callable_instances.rs` 与 `crates/lang-codegen/src/ssa/unit_plan.rs`：重导出 `is_scalar_value_class`。
- `crates/lang-codegen/src/ssa/unit_lower/closure/direct_borrowed.rs`：在 `prepare` 与 `variant_signature` 中允许可复制纯标量 `SsaTypeKind::Aggregate` 作为返回值。
- `crates/lang-cli/tests/native_cli/generic_mutating_callback.rs`：新增 `stdlib_fold_with_mutating_callback_supports_scalar_value_class_accumulator` 双入口原生回归（覆盖 `List`、`View`、`Array` 及嵌套 `value class`）。

## 验证

- `cargo test -p lang-cli --test native_cli generic_mutating_callback`：13/13 通过（单文件与 `--project` 双入口）。
- `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings`：0 warnings。
