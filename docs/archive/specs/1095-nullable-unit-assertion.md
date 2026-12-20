# SPEC-1095：可空 Unit 与可复制集合元素的非空断言

> **性质**：交付合同与验收账本 · **状态**：done · **读取时机**：核查可空 Unit 断言的原生降级与验收时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | done |
| 基点 | `fix/spec-1095`，`27eda7af4` |
| 所属 Phase | 4、5 |
| 路线图 | [N03](../../roadmap/by-stage.md) |
| 规范 | [Guide 09](../../guide/09-nullability-errors.md)、[Guide 12](../../guide/12-collections-destructuring.md)、[Guide 15](../../guide/15-conformance-and-staging.md)、[ADR-0033](../../adr/accepted/0033-inline-nullable-representation.md) |

## 范围

修复 `List<Unit?>` 的 `xs[index()]!!`，同时检查具名局部、形参、普通类和值类字段及透明分组。
形参覆盖调用者把 `println(...)` 的 Unit 结果直接借给 `Unit?` 参数、被调函数执行 `input!!` 的情形。
同根问题也可在 `List<Int?>` 复现，涵盖已有顺序下标读取支持的 Copyable 可空元素。
复用已核实的类型与所有权断言计划、内联可空布局和编译器绑定的中止路径。
仅在断言成功后复制内部值，保留原位置和临时资源的清理时机。不改语言、ABI、运行时或消费式提取规则。

## 验收

- 同一程序经单文件与项目两入口检查和运行，核对存在、空值、来源可复用、索引只求值一次及越界优先。
- 检查正常路径的临时资源释放、空值中止的输出与源码位置、后续副作用未执行。
- 核查 typed SSA 的存在位判别、成功与中止边，验证 SSA 并渲染 LLVM，回归只读 `Int?` 元素与 MoveOnly 拒绝。

## 复现

在 `27eda7af4` 加入[双入口回归](../../../crates/lang-cli/tests/native_cli/element_place_internal_errors.rs)。
两入口的 `check` 通过。修复前 `nullable_unit_assertion` 的三个测试与
`copyable_element_assertion` 的借入列表测试均未通过。具名 `List<Unit?>` 下标原生构建报
`InvalidModel / MissingFact`，分组传值、临时字段和借入列表报 `UnsupportedNode`。
对非可空元素和 `String?` 元素的两个拒绝对照分别得到 L0085、L0136。
另用经归档校验和核对的主干 `c073a0695` macOS Preview 运行相同源码。两个入口均在有值和空值的
`List<Unit?>` 下标断言中报 MissingFact，换成判空则输出 `source`、`index`、`after`。

## 修复与实测

- [断言准入](../../../crates/lang-codegen/src/ssa/refine/subset/heap.rs)在 Copy 计划下接受 Unit。
  顺序元素按前端的 `ContainerElement` 类别核对原元素位置与可空类型，继续执行既有下标检查。
  Map 索引保留临时结果路径。新增 [SSA 测试](../../../crates/lang-codegen/src/ssa/refine_subset_tests/routing/nullable_scalar_field.rs)
  在实现前报 `UnsupportedNode`，修复后确认受检位置读取的完整存在位进入 NullableBranch，
  空边直接 Abort，非空边以同源证明执行 NullableTake，并通过验证和 LLVM 渲染。
- 单独传入 `println(...)` 的调用者即使去掉被调函数中的断言也曾报 `UnsupportedNode`。
  [实参检查](../../../crates/lang-codegen/src/ssa/refine/subset/callable/arguments.rs)复用
  `completed_unit_argument` 标记调用者所需的可空适配。
- `consume(xs[index()]!!, return)` 的首个 `own Unit` 实参曾在断言成功后报 `InvalidModel`。
  [断言构造](../../../crates/lang-codegen/src/ssa/refine/build/aggregate_value.rs)在提取并完成清理后交付
  `Lowered::Unit`。后续实参提前返回时正常析构一次，空值中止时不展开析构。

macOS arm64，候选编译器 SHA-256 前缀 `6a60332b8608`。下表的 Cargo 测试均使用
`--offline --locked` 和 `--test-threads=2`。

| 验收项 | 命令或过滤器 | 结果 |
|---|---|---|
| 双入口行为 | `cargo test -p lang-cli --test native_cli -- nullable_unit_assertion copyable_element_assertion` | 7 项通过。索引求值一次，越界优先，空值退出 134 且定位断言起点，复制后来源仍可用。 |
| 既有实参、字段和断言 | `cargo test -p lang-cli --test native_cli -- nullable_unit_constructor collection_algorithms::unit_ nullable_scalar_field null_only_assertion` | 15 项通过。 |
| SSA、LLVM 与原生回归 | `cargo test -p lang-codegen --lib -- nullable_unit_assertion nullable_unit_constructor null_only_assertion bang_bang retired_enum_when_non_null_assertion grouped_inout_arguments copyable_map_elvis` | 8 项通过。 |
| 单文件与项目复测 | `kovenc check src/main.ko`、`kovenc run src/main.ko`、`kovenc check --project project.toml`、`kovenc run --project project.toml --entry main` | 20 份程序各 4 次符合预期。包含局部、形参、普通类与值类字段、临时接收者、分组下标、调用与分支。临时普通类在字段读取后析构一次。 |
| 单文件边界 | `kovenc run src/main.ko` | Array、MutableList 的可空 Unit，Char、Boolean、值类和枚举可空元素，inout 的 Unit? 与 Map 的原有整数断言通过。 |
| 差量 | `rustfmt --edition 2024 --check --config skip_children=true`、`git diff --check` | 通过。5 份变更 Rust 文件均未超过 1000 行。 |

合流复跑中，代码生成 37 项、原生 CLI 36 项通过，另含既有的集合写入、回退、类借用和
`Result<Unit?, E>` 三态传播对照。两组均无失败或忽略。

直接对临时 `listOf<Unit?>(...)[index()]` 断言或判空，在基点和候选均报 `UnsupportedNode`。
该边界属于临时容器的下标读取，本片不扩展接收者范围。
独立复核还发现下标直接为 `return` 时，操作数没有正常后继，也没有可供本片消费的 Copy 计划。
基点和本片对局部列表的 `xs[return]!!` 均报 MissingFact，借入形参版本报 UnsupportedNode。
这与索引表达式的一条分支可以返回、另一条分支继续的已验收情形分开跟踪。未运行全量或跨宿主门禁。
