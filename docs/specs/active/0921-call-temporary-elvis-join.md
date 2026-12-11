# SPEC-0921：调用临时值作 Elvis 左侧的汇合

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 refine 层调用临时值左侧的 Elvis 准入与汇合 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 语言规范 | [Guide 09 Elvis](../../guide/09-nullability-errors.md) |
| 路线图 | N03 |
| 前置 Spec | [SPEC-0920](0920-owned-nullable-elvis-join.md)（复用其顶层位置与回退限制） |

## 目标

原生后端编译并执行左侧为**直接调用产生的可空临时值**、右侧为同负载类型且正常完成的回退表达式的
Elvis，例如 `val n = pick(flag) ?: -1`、`return text(flag) ?: "dflt"` 与
`fun choose(flag: Boolean): Tag = make(flag) ?: Tag("x")`。此前这些写法无论负载是 `Int?`、`String?`
还是普通类，都在 refine 准入被拒绝，报 UnsupportedNode（SPEC-0920 记录的已知限制）。

## 设计

不新增 SSA 操作、所有权规则或兼容路径代码；只在 `refine/elvis.rs` 增加准入，并新增一个复用既有操作的构建器。

- **左侧调用**（两部分共用）：去掉括号后是直接调用顶层声明，无 receiver、无类型实参、不 abort，结果来源为
  owned，返回类型就是左侧可空类型，可分派；实参为空或全部是按位置传入的 Copyable 标量字面量／名字读取
  （与既有回退调用实参检查共用新函数 `scalar_call_arguments`）。
- **Copyable 标量负载**（Boolean、Char、整数、浮点）：`copyable_value_join` 新增调用临时值分支
  `copyable_call_temporary`，沿用既有 `copyable_elvis_join` 构建（`NullBranch` 后存在边 `NullableTake`、缺值边求值
  回退、两边 `Alias` 汇合）。回退形状与局部槽分支相同：字面量、名字、带符号整数字面量或标量实参调用。
  Copyable 临时值无需清理。
- **owned MoveOnly 负载**（`String` 或无类型实参的普通 `class`，非资源）：新准入 `owned_call_temporary_join` 与
  构建器 `owned_call_temporary_elvis_join`。
  - 位置：函数体顶层 `val` 初始化、顶层 `return` 值，或整个表达式函数体；外围没有循环、分支或待定借用状态。
  - 回退必须正常完成且不读取任何可空绑定（同 SPEC-0920：读取被收窄的可空局部会只在缺值边结束其视图）。
  - 回退不得引用任何 MoveOnly 绑定（局部、own 形参、类实例字段或方法接收者）：前端不为可正常完成的调用临时值
    Elvis 规划分支清理，回退中的移动或借用无法与存在边对齐（`fallback_reads_move_only`）。
  - 前端把该临时值整体交给 Elvis，不为它规划任何清理；准入要求确实不存在以该临时值为目标的清理事实。
    因此缺值边先 `Drop` 退役已证明为空的包装，再求值回退；存在边 `NullableTake` 取出负载交给结果。
  - 括号会把同一 owner 以每个 Group 节点登记为临时值别名：构建器要求临时值表中只有这一 owner 的别名，缺值边
    退役后整体清空，存在边经 `deliver(left)` 沿括号链移除。
  - 构建器保留与 SPEC-0920 相同的入口／出口检查：无循环、无待定视图或借用、缺值边结束后的活动视图与入口相同。
- 为复用，`named_owned_parameter_join` 中的顶层位置、回退可空读取与负载检查分别提为 `top_level_value`、
  `fallback_reads_other_nullable`、`owned_join_payload`，行为不变。

## 非目标与已知限制

- 循环体、分支体或 lambda 内，以及作为调用实参、字符串模板片段等非顶层位置的 owned 调用临时值 Elvis 仍不准入
  （报 UnsupportedNode）。
- 左侧为方法调用、泛型函数调用、带 String 或 MoveOnly 实参的调用仍不准入。
- 资源类型负载（带 `deinit` 或含资源字段）仍不准入。
- owned 路径下回退引用 MoveOnly 绑定（如 `s() ?: loc`、`s() ?: p`、`s() ?: h.name + "!"`、`s() ?: nameOf(h)`，以及只借用 String
  局部的 `s() ?: loc + "!"`）一律不准入。放开它们需要前端为该 Elvis 规划按边的分支清理，留给后继切片。
- Copyable 值类、枚举与 Range 负载的调用临时值不在本片（既有 Map 查询／getOrNull 分支不受影响）。
- safe call（`?.`）在 Guide 07/15 中仍留待后继，不在本片。

## 验收

- `native_cli nullable_elvis` 新增 4 项（前 2 项单文件与项目入口一致）：
  - Copyable：`Int?` 调用临时值在 `val` 初始化（含括号）与表达式体中接字面量、带符号字面量与调用回退；左侧
    调用每次只求值一次，回退只在缺值时求值，载荷 0 与 `false` 不被当作缺值；
  - owned：`String?` 与普通类调用临时值在顶层 `val` 初始化、`return` 与（带括号的）表达式体中接回退；左侧
    调用只求值一次，有值时不求值回退；
  - 回退读取另一被收窄局部时以 UnsupportedNode 结构化失败而非 InvalidModel，去掉 Elvis 的同形程序可构建。
  - 回退移动局部、移动 own 形参、读类字段或把类局部作实参时，均以 UnsupportedNode 结构化失败而非 InvalidModel。
- 对照（改动前与 main 等价的构建）：上述形状均报 UnsupportedNode。改动后的探针在 `leaks` 下均为 0 泄漏；循环
  内、分支内、带 String 实参与回退读取窄化局部的形状仍以 UnsupportedNode 结构化失败。
- 独立复审（新上下文，116 个探针）：发现回退移动或借用 MoveOnly 绑定时报 InvalidModel（4 种形态，改动前为
  UnsupportedNode；0920 的具名局部路径不受影响）。先以失败用例复现，再在准入加 `fallback_reads_move_only`；修复后
  全部探针无 InvalidModel、MissingFact 或崩溃，48 个可构建者在 `leaks` 下均 0 泄漏，其余为前端诊断或 UnsupportedNode。
  复审同时确认括号别名、String? niche 空包装的 `Drop`（2000 轮交替加 MallocScribble 等检查）与 0920 准入重构无问题。
