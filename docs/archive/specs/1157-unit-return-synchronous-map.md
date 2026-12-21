# SPEC-1157：同步可变捕获 map 支持 Unit 返回值与 List<Unit> 生成

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护同步映射回调独占捕获对 Unit 返回值与 List<Unit> 生成的支持时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-round4`，`main@0797d6b84` |
| 路线图 | [N04、S3](../../roadmap/by-stage.md) |
| 所属 Phase | 4、5 |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md#mutating-closure)、[Guide 12](../../guide/12-collections-destructuring.md#回调合同) |
| 前置 | [SPEC-1117](1117-non-scalar-input-synchronous-map-captures.md) |

## 背景与目标

`scoped_borrowed.rs`、`direct_borrowed.rs`、`verify_operation/container.rs` 与 `llvm/container/generate.rs` 此前在同步可变捕获的 `List` 初始化器路径上仅准入 12 种非 `Unit` 标量基元作为返回元素类型，导致 `xs.map { x -> total = total + x }` 这类返回 `Unit` 的同步可变捕获回调无法通过 `ContainerGenerate` 私有化。

## 实现摘要

- `crates/lang-codegen/src/ssa/unit_plan/callable_instances/scoped_borrowed.rs`：`list_element` 由 `scalar_primitive` 放宽为 `scalar_or_unit`。
- `crates/lang-codegen/src/ssa/unit_lower/closure/direct_borrowed.rs`：`variant_signature` 允许 `List<Unit>` 且对应 thunk 返回空列表（`[]`）。
- `crates/lang-codegen/src/ssa/verify_operation/container.rs`：`container_generate_contract` 与 `list_initializer_thunk` 接受零大小 `Unit` 元素的 void 返回初始化器。
- `crates/lang-codegen/src/llvm/container/generate.rs`：`Prepared::Static` 在 `layout.stride == 0` 时对 void 调用返回零值占位。
- `crates/lang-cli/tests/native_cli/collection_algorithms.rs`：新增 `mutating_sequence_map_supports_unit_returning_callbacks` 双入口原生回归（覆盖 `List`、`View`、`Array`、`MutableList`）。

## 验证

- `cargo test -p lang-cli --test native_cli mutating_sequence_map`：8/8 通过（单文件与 `--project` 双入口）。
- `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings`：0 warnings。
