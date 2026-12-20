# SPEC-1109：同步列表回调修改局部计数器

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：维护同步列表初始化器与独占捕获时 · **唯一真源**：本片范围与验收

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | 本地合流 `0bd75f24a003df40d410a318949d07ccedfda2b1`，主干 `358a87e98c80d3ba9fb307a77144d32d4c8d3e9e` |
| 路线图 | [N04、V5](../../roadmap/by-stage.md) |
| 所属 Phase | 4、5 |
| 规范 | [Guide 07](../../guide/07-calls-lambdas-closures.md#mutating-closure)、[Guide 12](../../guide/12-collections-destructuring.md#回调合同) |
| 前置 | [SPEC-1050](../../archive/specs/1050-view-map-initializer.md) |

## 目标与边界

让 `View<Int>.map`、`List<Int>.map` 的内联回调可以修改局部 `var` 计数器并返回
`Int`。按真实索引顺序恰好处理选中的元素，空输入不调用，调用返回后允许读写计数器。
复用前端已验证的捕获权限、实际借用形参、同步使用点、调用结束清理和私有直接调用。
要求返回自有 `List<Int>`，不放宽普通闭包的独占捕获、视图逃逸或用户下标权限。
不按算法名选路，不改变语言、普通 callable view ABI、运行时接口或依赖。

[实例规划](../../../crates/lang-codegen/src/ssa/unit_plan/callable_instances/scoped_borrowed.rs)核对最后一个内联
`(Int) -> Int` 实参、已选择的声明与泛型实例、捕获来源和每个调用点。除直接调用该形参外，
只增加表达式体返回 `List<Int>`、初始化器仅调用 `f(xs[i])` 的路径。来源必须是共享
`List<Int>` 形参或受信扩展的共享列表、视图接收者，下标来自原初始化器形参。
额外转交、非直接索引和存储回调均不能获得这份证明。

[私有初始化器](../../../crates/lang-codegen/src/ssa/unit_lower/closure/direct_borrowed/emit.rs)复用
Refine、[ADR-0016](../../adr/accepted/0016-interprocedural-borrow-abi.md) 的参数传递和
`ContainerGenerate` 的同步循环。来源和局部 `Int` 捕获以借用参数传入，末尾借用下标。
独占根按绑定分别物化，调用方仍在原清理点结束借用并写回。普通闭包环境没有新增独占槽。
直接向 `List<Int>(size)` 传入修改外部计数器的初始化器仍缺少这条调用路径。

## 验收

原始输入是本地合流教程 `limit-map-captured-counter`，保留于[双入口测试](../../../crates/lang-cli/tests/native_cli/collection_algorithms.rs)
的 `mutating_list_callback_visits_the_selected_view`，含末尾换行的 SHA-256 为
`140e82c3f731c00b10fa7893d6cc8e39deabac54a9f86a8f013c3fffb6b52f08`。

| 验收项 | 测试目标与过滤器 | 实际结果 |
|---|---|---|
| 原始教程和 List 对照 | `kovenc check`、单文件与项目 `run` | 基线检查通过，运行报 `UnsupportedNode`。修复后两入口分别输出 `4 6 2` 和 `2 4 3`，各有末尾换行 |
| 直接调用及初始化器 | `native_cli` 的 `mutating_list_callback`、`generic_mutating_callback::` | 19 项通过，含同一来源的局部副本、顺序相反的独占捕获、普通只读调用、空视图、同形自定义函数及逃逸反例 |
| SSA 与 LLVM | `lang-codegen --lib` 的 `view_initializer`、`direct_borrowed_variants_are_per_site`、`generated_container_requires`、`runtime_length_generation_calls`、`borrowed_generation_`、`runtime_generator_`、`synchronous_runtime_references_use_refine`、`runtime_length_container_calls`、`trusted_extensions_with_borrowed_callback_parameters` | 49 项通过，覆盖普通构造、私有调用及篡改。遗漏、错序、重复或提前结束借用，用共享捕获替换下标、以下标替换共享捕获或返回值均被拒绝 |

本地在 macOS arm64 使用 Cargo `--offline --locked`。原生行为测试后补强初始化器正常返回值
与唯一直接调用结果的一致性，篡改回归先失败后通过，重新构建 `kovenc` 并复跑原始两入口。
未执行全量、双宿主 CI、发布门禁或新增形式化证明。

## 独立复核与补充回归

- 对两个初值相同的局部变量分别更新时，首版会共用一个 SSA 值并报 InvalidModel。
  为独占捕获建立独立值后，`var b = a` 与 `val b = a` 的两种入口分别输出
  `5 9 6 3`、`4 7 6 1`，未捕获的副本保持原值。相反捕获顺序的两次调用与普通只读调用混用时，
  各次更新归属正确。131072 个元素的视图对照通过。
- 单表达式初始化器只授权真实来源和原始索引。13 份非同形对照保留 UnsupportedNode，
  不再把不满足约束的调用交给依赖该证明的构造器。普通只读路径不受限制。
- 长度表达式另含列表构造时，初版也为内层构造查找外层证据，导致 MissingFact。
  [修订版](../../../crates/lang-codegen/src/ssa/refine/build/direct_capture_worker.rs)
  仅对证明中记录的构造调用使用私有初始化器，同时核对初始化器身份及唯一的借用记录。
  两入口先各输出两行 init，再输出 `4 6 2`。原始内层构造对照输出 `18 189 1900 1900`。
- 本机还通过了 `cargo check --release -p lang-codegen --lib`。
  长度修订后，`native_cli` 的 `collection_algorithms::`、`generic_mutating_callback::`、
  `collection_first_last::` 合计通过 50 项。同组 49 项代码生成回归和定向 Clippy 复跑通过。未验证正式发行。
- 这里验证的是直接赋值。复合赋值、数组或可变列表上的同形计数仍报 UnsupportedNode。
  [已知限制](../../tutorials/known-limitations.md)保留实际失败的数组写法和可执行的循环对照。
