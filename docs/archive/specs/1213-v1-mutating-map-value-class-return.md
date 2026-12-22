# SPEC-1213：同步可变捕获 map 支持可复制纯标量 value class 返回值与 List<T> 生成

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护同步映射回调独占捕获对可复制纯标量 value class 返回值与 List 生成的支持时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | 分支基点 `1249ed291`（[SPEC-1212](1212-v1-nullable-string-when-literal-concat.md)），代码提交 `d4e961331` |
| 所属 Phase | 2、3、4 |
| 路线图 | [N04](../../roadmap/by-stage.md) |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md)、[Guide 12](../../guide/12-collections-destructuring.md) |
| 前置 | [SPEC-1157](1157-unit-return-synchronous-map.md)、[SPEC-1159](1159-value-class-return-mutating-callbacks.md) |

## 目标与边界

将 [SPEC-1159](1159-value-class-return-mutating-callbacks.md) 的可复制纯标量 `value class` 返回值支持从非 `List` 初始化器回调（如 `fold`）扩展至同步可变捕获的 `List` 映射初始化器（如 `xs.map { x -> seen = seen + 1; Pair(x, x + 10) }`），覆盖 `List`、`View`、`Array`、`MutableList` 及嵌套纯标量 `value class`。

- `crates/lang-codegen/src/ssa/unit_plan/callable_instances/scoped_borrowed.rs`：`list_element` 与回调 `return_type` 放行 `scalar_value_class`。
- `crates/lang-codegen/src/ssa/unit_lower/closure/direct_borrowed.rs`：`variant_signature` 对 `List<T>` 元素使用 `scalar_or_vc`，并移除未使用的局部 `scalar` 闭包。
- `crates/lang-codegen/src/ssa/verify_operation/container.rs`：新增 `is_scalar_value_aggregate`（递归校验 `Ownership::Copyable` 的非空 `Aggregate` 仅含标量基元或同类嵌套聚合，带环检测），放行对应 `List` 初始化器元素。
- 顺带记录：`List<Pair>` 下标后直接读字段（如 `ys[1].a`）仍触发前端 `ownership analysis contains deferred codegen facts`，属于独立边界；本片新增测试改用 `for` 遍历读取 `Pair` / `Wrap` 字段验证值正确性。

## 验收

- 同步可变捕获 `map` 可返回单层及嵌套可复制纯标量 `value class` 并生成 `List<T>`。
- 既有 `mutating_sequence_map` 回归全部通过。

## 本地实测

macOS arm64，LLVM 21.1.8。

| 验收项 | 目标与过滤器 | 实测结果 |
|---|---|---|
| 原生双入口回归 | `cargo test -p lang-cli --test native_cli mutating_sequence_map` | **9 passed; 0 failed**（9.90s；含新增 `mutating_sequence_map_supports_scalar_value_class_callbacks`）。 |
| 静态检查 | `cargo clippy -p lang-codegen -p lang-cli --tests -- -D warnings` | **0 warnings**（31.73s，清理 unused `scalar` 变量后重跑）。 |

## 未运行项

- 全仓 `cargo test`、远端 Linux CI、ASan/LSan 未在本次环境中运行。
- 注：清理 `direct_borrowed.rs` 中未使用的局部 `scalar` 闭包后未重复运行 `mutating_sequence_map`（该闭包无引用，已重新通过 `clippy -D warnings`）。
