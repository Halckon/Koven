# E3-01：构造实参里的字面量 while 提前退出

> **性质**：非规范回归索引 · **状态**：in-progress · **读取时机**：核销扩展语料时 · **唯一真源**：本页的 E3-01 扩展用例

## 边界与原样探针

独立候选最初基于 `920da6f0`，后在 `c073a069` 上刷新并复验。与 #922 独立，尚未交付。
沿用 [原样探针](../../crates/lang-codegen/src/ssa/refine_subset_tests/temporary_sequential_for.rs)
`TERMINATING_CONSTRUCTOR_PREFIX`：首实参打印，第二实参两个臂各为
`while (true) { return }`。保留路线已有正确行为，普通前端事实仍认为可能继续。

**内部合同。** 不改普通 `loop_falls_through` 和普通表达式完成性；仍保留诊断及 recovery。
前端 `checker/while_flow.rs` 在真实循环帧结束时核对可达正常回边和同帧跳转，
`checker/constructor_return.rs` 以此签发同分析、来源限定证明，
绑定循环、条件、body 和 callable。只认成功定型为 Boolean 的字面量 true、
当前 Unit 函数中的单条无值 return、无本循环的可达 break、continue 或普通回边。
嵌套循环 jump 和闭包 return 不得充当当前帧退出；缺失、矛盾或 recovery
事实不签发。不得用 pending 失效事实、空键集或测试侧扫描代替真实退出边。

非泛型 class 的两个 Int 实参中，构造生产者仅在首实参普通完成、
第二实参两条实际可达臂都满足证明时，
使用已有终止构造计划：首项 delivery、第二项 terminating、无构造根。
Refine 的 `subset/while_route.rs` 只用同一证明为确切循环解除准入障碍，
`subset/heap/terminated_construction.rs` 和 `build/aggregate_value.rs`
核对来源和真实退出、保留求值顺序；不得重复 AST 逻辑、豁免其他循环，
或在缺证时删除既有退路。如果不能独立承载专用事实，应先停，不改普通结论。

原样行为和既有 Guide 语义不变，不改 Guide，不把本地证据当作交付。
[SPEC-0341](../../docs/specs/active/0341-shared-lowering-core.md) 的普通共享化不被解释为
通用常量折叠或任意 while 的终止许可。

**验收。** 普通 Refine 的原样程序应只执行一次前缀并走两条真实 return，
没有构造分配、读取、析构或随后语句；默认单文件和分文件 Project 分别实际运行
flag true/false。保留已迁移的 `loop { return }` 邻例。
[对照](../../crates/lang-codegen/src/ssa/refine_subset_tests/temporary_sequential_for/constructor_while_controls.rs)
包含 false、运行时条件、同帧 break/continue、嵌套 break、闭包 return；
仅一臂终止不颁发构造证明。未合入，不退休其他 Compatibility 消费者。

**最初本地实测（2026-12-19，macOS，基线 `920da6f0`）。**
`cargo test --locked --offline -j2 -p lang-codegen --lib -- terminating_constructor_prefix constructor_while_real_exit`
通过 4/4（前缀顺序、两条 return、无分配、七类反例、单文件原生输出）。
`cargo test --locked --offline -j2 -p lang-cli --test project_cli constructor_while_returns_before_allocation`
通过 1/1（单文件与分文件 Project 均退出成功，精确 stdout 为两个
`first argument` 行、stderr 为空，不执行后续打印）。未运行 Linux 或远端 CI。

**刷新复验（2026-12-19，macOS，基线 `c073a069`，候选 `1cf5a34f`）。**
独立构建缓存、同次串行定向验证共 13/13：
`terminating_constructor_prefix` 3/3，`constructor_while_real_exit_controls` 1/1，
上游 `mixed_constructor_loop` 8/8，`constructor_while_returns_before_allocation_in_both_public_entries` 1/1。
本次文档拆分不改以上候选中的任何生产代码、测试或预期输出。

**当前主干刷新复验（2026-12-20，macOS，基线 358a87e9，候选 5c82aadc）。**
在候选 `5c82aadc556aa23d9d9b992ce9d6dced328c10da` 上，
`project_cli` 的 `constructor_while_returns_before_allocation_in_both_public_entries`
定向通过 1/1。该测试实际覆盖默认单文件与分文件 Project 两入口；日志 SHA-256
`cfaef29db9a0cb4e31b1a13edde5e60bcef35bea165030a2b4adc2572fdc869e`。
上一段 13/13 仅属于旧基线，本轮未重跑该组，也未运行 Linux 或远端 CI；
本条记录不改变实现、验收范围或交付状态。
