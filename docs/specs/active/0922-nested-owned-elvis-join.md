# SPEC-0922：分支与嵌套块内的 owned Elvis 汇合

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 refine 层 owned Elvis 汇合的位置准入 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 语言规范 | [Guide 09 Elvis](../../guide/09-nullability-errors.md) |
| 路线图 | N03 |
| 前置 Spec | [SPEC-0920](0920-owned-nullable-elvis-join.md)、[SPEC-0921](0921-call-temporary-elvis-join.md) |

## 目标

SPEC-0920（具名 owned 可空局部或 own 形参）与 SPEC-0921（直接调用临时值）的 owned Elvis 汇合，此前只在函数体
**顶层** `val` 初始化或 `return` 值位置准入。写在分支或嵌套块里的同样形状，例如

```koven
if (n == 0) {
    val s = text(flag) ?: "zero"
    println(s)
} else {
    val t = tag(flag) ?: Tag("other")
    println(t.name)
}
```

在 refine 准入被拒绝，报 UnsupportedNode。本切片让这些位置原生编译执行。

## 设计

不新增 SSA 操作、构建器或所有权规则；只改 `refine/elvis.rs` 的位置判定 `top_level_value`，两条既有准入路径
（`named_owned_parameter_join`、`owned_call_temporary_join`）共用。

- 判定改为递归：在函数体 block 的语句中查找以该 Elvis 为初始化的 `val` 或为值的 `return`，并进入：
  - 嵌套 `block { }`；
  - 语句位置 `if` 的 then 分支与 else 分支（含 `else if` 链）；
  - **无 subject** 的 `when` 各分支体。
- 不进入：`while`/`for`/`loop` 体、lambda 体、带 subject 的 `when`、作为取值表达式的 `if`（如 `val x = if … `
  的分支内部）。
- 理由：refine 一旦准入，构建器出错不会回退。构建器入口要求没有循环、待定视图、待定借用与临时值，出口要求活动视图
  与入口相同。语句位置的 if/无 subject when 的条件在进入分支前已结束求值，分支内的窄化视图在汇合两条边上不变；
  循环会带入循环状态，subject `when` 可能让 subject 的借用或负载视图跨分支保持，均由准入拒绝。
- 分支出口析构守卫（复审修复）：Elvis 所在路径随后 `return` 时，前端会把在该路径上不再使用、但其它路径仍使用的
  绑定的析构挂到 Elvis 的 `BranchExit`。若该绑定是窄化中的 owned 可空局部，析构会在一条边上结束其视图，构建器
  出口检查失败。新增 `branch_exits_drop_only`：该 Elvis 的 `BranchExit` 上只允许析构 operand 本身（具名路径），
  或类型为非可空 String／普通类的绑定（这类绑定不可能持有视图）；其余情况在准入拒绝。
- 回退表达式、负载与左侧调用的其余限制（回退不读其它可空局部、不引用 MoveOnly 绑定、负载为非资源 String
  或无类型实参普通类、调用实参只为标量字面量或名称）沿用 SPEC-0920/0921，不变。

## 非目标与限制

- 循环体、lambda、带 subject 的 `when`、取值 `if` 内的 owned Elvis 仍报 UnsupportedNode。
- 回退借用或移动 MoveOnly 绑定（如 `s() ?: loc + "!"`）仍按 SPEC-0921 拒绝，需前端按分支规划清理后另片放开。
- 保守拒绝：Elvis 分支出口上被析构的是可空或 enum 等可能持有视图的绑定时，即使当时没有活动视图，也报
  UnsupportedNode（如分支内 `return o ?: "x"`，而外层可空局部 `p` 在其它路径仍被使用）。
- 不改变前端诊断：在分支内消费具名 own 形参后再在外层使用，仍由前端报 L0131。

## 验收

- `crates/lang-cli/tests/native_cli/nullable_elvis.rs`：
  - `nested_owned_elvis_joins_inside_branches_and_blocks`：双入口执行 if/else-if/else 内 String 与类负载的调用临时值
    Elvis、分支内条件消费 own 形参（未走分支时按原路径析构）、无 subject `when` 与其内 `block { }`、分支内
    `return` Elvis，输出逐行核对。撤去实现时该测试以 UnsupportedNode 失败。
  - `nested_owned_elvis_rejects_loops_subject_when_and_value_if`：while 体、Int subject `when`、取值 `if`、lambda
    内四种位置构建退出码 2，含 UnsupportedNode，不含 InvalidModel；第五例为复审发现的“分支内 `return o ?: …`
    且窄化中的可空局部在其它路径仍被使用”，去掉分支出口析构守卫时该例以 InvalidModel 失败。
- 本地探针（scratchpad，不入库）：分支内窄化视图保持、else-if 链、分支内先跑 for 循环后 Elvis、嵌套 if 中 return、
  无 subject when 中具名 own 形参等可构建形状输出正确，`leaks --atExit` 均为 0 泄漏；循环、subject when、取值 if、
  lambda 内仍以 UnsupportedNode 结构化失败。

## 复审记录

- 独立复审（新上下文子代理）写 93 个探针，覆盖分支条件中的借用与窄化、else-if 链、四层嵌套、多处 Elvis、析构
  顺序、类方法与泛型函数、while 内 if、subject when 内嵌无 subject when 等。发现 1 类缺陷：具名 own Elvis 在
  分支内且所在路径随后 return，另一窄化中的 owned 可空局部在其它路径仍被使用时报 InvalidModel（7 个探针，同一
  根因，出错于 `named_owned_elvis_join` 缺值边出口视图检查）。未发现泄漏、panic、MissingFact 或输出错误。
- 修复：先在反例测试补该形状（去掉守卫时 InvalidModel 失败），再加 `branch_exits_drop_only`。首版守卫拒绝任何
  非 operand 析构，误拦 6 个原本正确的形状；收窄为放行非可空 String／普通类绑定后，复审 93 个探针重跑：内部错误
  0、可构建 67（复审时 68，差额 p56 为上述保守拒绝）、`leaks` 全部 0 泄漏，可构建程序输出与复审时一致。
