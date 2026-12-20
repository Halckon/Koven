# SPEC-1113：数组和可变列表的同步映射回调

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护同步映射的来源和独占捕获时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | 本地合流 `c53c941a1eb322c56d53019b8b2bbbf21d83d040` |
| 路线图 | [N04、S3](../../roadmap/by-stage.md) |
| 所属 Phase | 4、5 |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md#mutating-closure)、[Guide 12](../../guide/12-collections-destructuring.md#回调合同) |
| 前置 | [SPEC-1109](../../archive/specs/1109-synchronous-list-callback-captures.md) |

## 目标与边界

让受信扩展的 `Array<Int>` 与 `MutableList<Int>` 共享接收者复用同步列表初始化器。
内联 `(Int) -> Int` 回调可直接赋值更新局部 `Int`，按索引升序各调用一次并返回自有
`List<Int>`。空输入不调用，正常返回后计数器和原容器可再次读写。

沿用已选择的声明、真实来源、原始下标、临时借用及清理点、私有调用和 SSA 验证。
不按名称授权，不放宽视图来源、普通函数形参或闭包逃逸，不扩展复合赋值、ABI 或运行时。

[实例规划](../../../crates/lang-codegen/src/ssa/unit_plan/callable_instances/scoped_borrowed.rs)
将受信扩展的接收者符号与实际借用根逐一核对。
[生成指令验证](../../../crates/lang-codegen/src/ssa/verify_operation/container.rs)
区分直接来源与视图背后的列表，核对共享权限和元素类型，仍只允许自有列表结果。

## 验收

[双入口测试](../../../crates/lang-cli/tests/native_cli/collection_algorithms.rs)中
`mutating_sequence_map_runs_the_counter_examples` 保留基点教程的数组原例，
可变列表仅替换构造函数。含末尾换行的 SHA-256 分别为
`8bf22c06cda909dc7584ccc6833630b9a761ae615e2c3c4bfcfe123c97ac79de` 和
`ad499926ed8838b551bfd683208b0a64ab6f9f765e928bf5610ec1e258974995`。
本机 macOS arm64 使用 Cargo `--offline --locked`。

| 验收项 | 测试目标与过滤器 | 实际结果 |
|---|---|---|
| 原始两例 | 单文件和项目的 `kovenc check`、`run` | 基线两入口检查成功，运行报 `UnsupportedNode`。修复后两例两入口均退出 0，输出 `4 6 2` 及换行 |
| 调用顺序与借用结束 | `native_cli` 的 `mutating_sequence_map` | 3 项通过。两类空输入均未调用回调。调用后能修改数组、追加可变列表并再次修改计数器，先前结果保持原值。回调内修改来源报 L0135，普通同形函数仍报 `UnsupportedNode` |
| SSA 来源与篡改 | `lang-codegen --lib` 的 `view_initializer`、`direct_borrowed_variants_are_per_site`、`trusted_extensions_with_borrowed_callback_parameters`、`generated_container_requires`、`runtime_length_generation_calls`、`borrowed_generation_` | 39 项通过。异名受信扩展先报 `UnsupportedNode`，修复后按对应共享来源生成列表。互换同类型独占捕获或伪造数组、可变列表为视图来源，均在生成指令处被拒绝 |
| 其他形态对照 | 分别替换回调赋值、计数器、输入或返回类型 | 两类接收者的 `+=`、`Long` 计数器、`Long` 输入或 `Long` 结果仍报 `UnsupportedNode`，只读对照仍输出 `4 6 0` |

合流至 `main@aaefbdff1` 后，上述 39 项 `lang-codegen --lib` 测试、11 项 `native_cli` 测试、`cargo fmt --check` 与 `cargo clippy --locked --offline -p lang-codegen -p lang-cli --lib --tests -- -D warnings` 均通过。本片未运行全量测试、双宿主 CI 或发布门禁。
