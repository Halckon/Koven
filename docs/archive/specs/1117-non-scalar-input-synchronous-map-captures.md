# SPEC-1117：同步 map 独占捕获借用非标量输入元素生成标量列表

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护同步映射回调独占捕获对非标量容器元素的共享借用时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `feature/v1-1112-1113`，`main@aaefbdff1` |
| 路线图 | [N04、S3](../../roadmap/by-stage.md) |
| 所属 Phase | 4、5 |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md#mutating-closure)、[Guide 12](../../guide/12-collections-destructuring.md#回调合同) |
| 前置 | [SPEC-1115](../../archive/specs/1115-scalar-synchronous-map-captures.md)、[SPEC-1116](../../archive/specs/1116-floating-inout-and-callback-compound-assignment.md) |

## 目标与边界

放开 `List<T>`、`View<T>`、`Array<T>`、`MutableList<T>` 同步 `map` 独占捕获路径对输入元素类型 `T` 的标量限制，使 `String`、MoveOnly `class`（含 `deinit`）、Copyable `value class` 等任意元素类型均可在同步 `map` 回调中以共享借用传入、独占修改外部标量局部并生成标量 `List<R>`。
输出元素 `R` 与被捕获局部变量仍限定为非 `Unit` 标量基元（确保输入借用无法逃逸到捕获或结果列表），循环下标仍为 Koven `Int`，`RangeView` 生成源仍限于 `List`；不改变前端语义、运行时或 ABI。

[规划器](../../../crates/lang-codegen/src/ssa/unit_plan/callable_instances/scoped_borrowed.rs)取消对同步 `map` 回调借用形参及源容器元素类型 `T` 的标量基元限制；[直接借用变体声明](../../../crates/lang-codegen/src/ssa/unit_lower/closure/direct_borrowed.rs)在 `variant_signature` 中允许任意共享借用元素形参；[容器验证器](../../../crates/lang-codegen/src/ssa/verify_operation/container.rs)放开输入容器及 `RangeView` 源的元素类型检查，继续严格校验输出 `List<R>` 元素与所有捕获均为标量基元。

## 验收

本机 macOS arm64 使用 Cargo `--offline --locked`。

| 验收项 | 命令或过滤器 | 实际结果 |
|---|---|---|
| SSA 生成与验证单元测试 | `cargo test --locked --offline -p lang-codegen --lib -- view_initializer direct_borrowed_variants_are_per_site trusted_extensions_with_borrowed_callback_parameters generated_container_requires runtime_length_generation_calls borrowed_generation_ mutating_sequence_map_borrows_move_only_and_string_elements_into_scalar_lists` | 41 项通过，验证 MoveOnly `Item` 视图经独占标量捕获映射到 `List<Int>` 通过 SSA 验证 |
| 原生端到端测试 | `cargo test --locked --offline -p lang-cli --test native_cli -- mutating_sequence_map mutating_list_callback` | 15 项通过，覆盖 `View<Item>`（验证确定性 `deinit` 顺序）、`List<String>`、`Array<String>`、`MutableList<String>` 与 `List<Pair>` 值类双入口运行 |
| 格式、Clippy 与尺寸 | `cargo fmt --check`、`cargo clippy --locked --offline -p lang-codegen -p lang-cli --lib --tests -- -D warnings` | 全部通过，修改文件均不超过 1000 行 |

本片未运行全量测试、双宿主 CI 或发布门禁。
