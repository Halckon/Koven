# SPEC-1085：构造、下标和表达式保留已求值的副本

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查后续实参改写先前读取的变量时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `2ffd9d1012a25434322e360452fd8fe5fa3e8d61` |
| 所属 Phase | 4、5 |
| 路线图 | [B14、N02](../../roadmap/by-stage.md) |
| 规范 | [Guide 04](../../guide/04-expressions-operators.md)、[Guide 10](../../guide/10-ownership-borrowing-drop.md)、[Guide 11](../../guide/11-copyability-layout-construction.md)、[Guide 12](../../guide/12-collections-destructuring.md) |

## 范围

列表式构造已求值的 Copyable 元素需要在下一个实参重新绑定来源之前保留当时的值。
核查 `arrayOf`、`listOf` 和 `mutableListOf` 的普通标量及可空 Unit，区分缺失和存在。
分组及一元正号保留相同值，不能让已求值的下标、插入位置或按值实参随来源一起变化。
同一问题也涉及交换的首个下标、复合赋值的写回下标、名义构造的字段和二元表达式的左操作数。
非空 Map 构造需要保留已求值的 Copyable `Pair`，`put` 和下标赋值需要保留求值时的键。
[成员调用](../../guide/08-class-family-members.md)在显式实参求值前复制按值接收者中的 Copyable 值。
[`when`](../../guide/06-blocks-control-flow.md) 对标量主体只求值一次，整数区间的下界也先于上界保存。
按[可空主体规则](../../guide/09-nullability-errors.md)，即使主体为空，也要对已到达的普通条件
求值一次。匹配后跳过后续条件。
条件内重写局部并重新判空时，主体比较继续用原值，后续条件和分支内的局部读取使用重新证明的值。
保持现有 MoveOnly 的交付与释放、越界检查和提前退出顺序，不改变语法、所有权规则或 ABI。

## 验收

先复现后续 `inout` 调用重写来源导致的错值，再用同一份程序核对单文件和项目入口。
覆盖分组、连续合法一元正号、元素替换和插入、按值函数调用及闭包调用。
核对交换和复合赋值的位置、按源码顺序求值并按声明顺序交付的构造参数、算术和区间的左操作数。
复验原有可空 Unit 顺序集合用例、提前退出和资源交付。

## 实现与复验

Refine 先收集各实参的槽，再按目标顺序交付。若槽仍指向可重写的局部，后续实参的写回
会覆盖已经读到的值。列表式构造、普通类、值类和枚举构造在适配实参后复用
[具名绑定快照](../../../crates/lang-codegen/src/ssa/refine/build/value.rs)。
快照检查来源与当前槽的身份，跳过 MoveOnly。交换先保存首个下标，复合赋值在读和写时使用同一索引。

[一元正号](../../../crates/lang-codegen/src/ssa/refine/build/scalar_text.rs)在操作数仍指向绑定时
保存其值。合法的两层正号可写成 `+ +i` 或 `+(+i)`。
[普通标量和区间](../../../crates/lang-codegen/src/ssa/refine/build/expression.rs)在求值可能改写来源的
右操作数前保存左值，右侧为直接名称或字面量时保留已有槽身份。

独立复核发现同类问题还影响 [Map 构造和写入](../../../crates/lang-codegen/src/ssa/refine/build/map.rs)、
[按值接收者](../../../crates/lang-codegen/src/ssa/refine/build/rc.rs)和
[`when` 条件](../../../crates/lang-codegen/src/ssa/refine/build/when.rs)。
三处复用同一快照，`when` 的可空和非空标量共用保存点，比较保留原值，分支内读取与重赋值仍核对原符号的窄化事实。
共享、独占接收者和 MoveOnly 交付仍沿原路径处理。

复核还发现可空主体为空时跳过了普通条件的求值。
[可空标量比较](../../../crates/lang-codegen/src/ssa/refine/build/when/nullable.rs)先求值当前普通条件，
再检查主体的存在位。只有存在边提取载荷并比较。若前序显式 `null` 已排除空值，则复用原载荷。
两条可空标量路径都在重新求值主体后清除旧窄化。比较仍使用主体副本。
如果条件对局部重新判空，沿用[当前控制流边的窄化值](../../../crates/lang-codegen/src/ssa/refine/build/copyable_narrowing.rs)，
后续条件和分支不会用原载荷覆盖这个值。

| 验收项 | 测试目标与过滤器 | 本机结果 |
|---|---|---|
| 基点复现 | [新增原生回归](../../../crates/lang-cli/tests/native_cli/element_place_internal_errors.rs)中七项快照与资源对照 | 六项输出错误，MoveOnly 对照通过。普通标量前三个副本分别被下一次写回的 4、5、6 覆盖 |
| 双入口修复 | `lang-cli --test native_cli` 的 `element_place_internal_errors::` | 23 项通过。三种容器、名义构造、下标、直接调用、闭包与二元表达式保留旧值，资源在提前退出和正常路径上各析构一次 |
| 相邻求值与拒绝 | 同一目标的 `collection_swap::`、`checked_integer_arithmetic::`、`collection_algorithms::by_value_unit`、`collection_algorithms::unit_arguments_keep_source_order_and_stop_before_dispatch_on_return`、`value_class_equality::value_class_equality_keeps_left_value_when_right_reassigns_its_local` | 18 项通过。合计 41 项通过，无失败或忽略，另有 712 项未选中 |
| 格式与改动范围 | `cargo fmt -p lang-codegen -p lang-cli -- --check`、`git diff --check`、`python3 scripts/check_rust_sizes.py --base 2ffd9d101` | 通过。五个已有尺寸例外均未改动。未执行全量测试或跨平台验收 |
| 独立复核后补的五项回归 | `native_cli` 的 [非空 Map](../../../crates/lang-cli/tests/native_cli/non_empty_map_of_native.rs)、[接收者](../../../crates/lang-cli/tests/native_cli/borrowed_class_field_argument.rs)和[整数区间](../../../crates/lang-cli/tests/native_cli/integer_range.rs) | 五项修复前均输出错误，修复后双入口通过。两种 Map 工厂保留原键值，写入命中原键。接收者得到 9，调用后变量为 5。条件写入保留原主体及下界 |
| 后补定向复验 | 上一行三个模块，另选 `nullable_subject_join` 中五项标量和共享 String 用例及 `text_bytes` 中临时 MoveOnly 枚举主体清理用例 | 共 25 项通过，含上述五项，无失败或忽略，733 项未选中。分支内重赋值后可重新判空，另测两份失效窄化仍报 L0085。六个增量文件的 rustfmt 与差异检查通过 |
| 空主体上的普通条件 | `integer_range::`、`nullable_subject_join` 的四项可空标量用例及 `value_class_equality` 的两项可空字段用例 | 新回归先失败，修复后定向 10 项通过，无失败或忽略，749 项未选中。空主体依次输出 `next`、`null`、`modified`，命中后跳过下一条件。另测逗号分组、显式空条件和窄化后重赋值，结果符合预期 |
| 选择器内重新判空 | 同一组过滤器增加五项双入口回归 | 原先直接赋值和 `inout` 后读到旧值，后续条件和空分支报 MissingFact。首版修复又复现嵌套与循环误读。改为新主体读取时清理后，15 项通过，无失败或忽略，749 项未选中。另测十份单文件均符合预期，两份失效窄化仍报 L0085 |
