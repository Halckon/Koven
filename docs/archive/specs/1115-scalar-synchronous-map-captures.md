# SPEC-1115：同步 map 独占捕获与生成扩展到全部标量基元类型

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护同步映射闭包独占捕获与通用标量 `ContainerGenerate` 时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1112-1113`，`main@aaefbdff1` |
| 路线图 | [N04、S3](../../roadmap/by-stage.md) |
| 所属 Phase | 4、5 |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md#mutating-closure)、[Guide 12](../../guide/12-collections-destructuring.md#回调合同) |
| 前置 | [SPEC-1109](../../archive/specs/1109-synchronous-list-callback-captures.md)、[SPEC-1113](../../archive/specs/1113-array-mutable-list-map-captures.md)、[SPEC-1114](../../archive/specs/1114-inout-and-callback-compound-assignment.md) |

## 目标与边界

把 `List<T>`、`View<T>`、`Array<T>`、`MutableList<T>` 同步 `map` 回调的独占局部捕获与直接借用生成路径从仅限 `Int` 扩展到全部 12 种非 `Unit` Copyable 标量基元类型（`Boolean`、`Char`、`Byte`、`Short`、`Int`、`Long`、`UByte`、`UShort`、`UInt`、`ULong`、`Float`、`Double`），允许输入元素类型 `T`、输出元素类型 `R` 与被捕获局部变量类型互不相同。
`List` 初始化器的循环下标仍严格约束为 Koven `Int`；`RangeView` 生成源仍限于 `List`；不改变运行时或 ABI。

[规划器](../../../crates/lang-codegen/src/ssa/unit_plan/callable_instances/scoped_borrowed.rs)将标量基元判定统一到输入容器元素、输出 `List<R>` 元素与被捕获局部变量；[直接借用变体声明](../../../crates/lang-codegen/src/ssa/unit_lower/closure/direct_borrowed.rs)放宽 `variant_signature` 对非 `Int` 标量 `(T) -> R` 与 `List<R>` 的检查，并显式将初始化器末尾索引形参固定为 Koven `Int`（避免误复用 `layout.lambda_entry` 的元素类型 `T`）；[容器验证器](../../../crates/lang-codegen/src/ssa/verify_operation/container.rs)放开标量元素与标量捕获，保持下标为 Koven `Int` 且 `RangeView` 仅接受 `List` 源。

## 验收

本机 macOS arm64 使用 Cargo `--offline --locked`。

| 验收项 | 命令或过滤器 | 实际结果 |
|---|---|---|
| SSA 生成与验证单元测试 | `cargo test --locked --offline -p lang-codegen --lib -- view_initializer direct_borrowed_variants_are_per_site trusted_extensions_with_borrowed_callback_parameters generated_container_requires runtime_length_generation_calls borrowed_generation_ mutating_sequence_map_supports_mixed_scalar_elements_and_captures` | 40 项通过，含混合标量 `List<Long>.drop(1).map`（`Long` 捕获转 `List<Boolean>`）与伪造非 `List` 视图拒绝 |
| 原生端到端测试 | `cargo test --locked --offline -p lang-cli --test native_cli -- mutating_sequence_map mutating_list_callback` | 13 项通过，覆盖 `Long`、`Double`、`Float`、`Boolean`、`Char` 等跨类型映射与独占捕获写回 |
| 格式、Clippy 与尺寸 | `cargo fmt --check`、`cargo clippy --locked --offline -p lang-codegen -p lang-cli --lib --tests -- -D warnings` | 全部通过，修改文件均不超过 1000 行 |

本片未运行全量测试、双宿主 CI 或发布门禁。
