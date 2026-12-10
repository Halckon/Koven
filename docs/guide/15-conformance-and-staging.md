# Koven v0.72：一致性、Phase 与实施边界

> **性质**：规范性语言规范 · **状态**：current（v0.72） · **读取时机**：判断规范权限、Phase 归属、实现门禁和明确非目标时 · **唯一真源**：本页

本页是现行 Koven v0.72 规范的一部分。规则正文优先于示例；未在本页定义的相邻概念通过链接转交给对应领域页面。

## 不支持自定义属性 Getter/Setter

真实 Kotlin 的 `val x: Int get() = ...` / `var y: Int set(value) { ... }`（自定义属性访问器）**在本语言 v1 中不支持**，和扩展函数一样列入“去掉的语法糖”清单：属性访问始终直接对应存储字段，不允许拦截读写。原因：自定义访问器要求类型检查器处理访问器返回类型与声明属性类型的一致性校验、`field` 关键字访问底层存储等额外机制，复杂度收益比低，与“去掉语法糖、保留核心”的项目定位一致。

## 动态分发与匿名对象边界

N1a 只按[范围 carrier 合同](12-collections-destructuring.md#n1a-单来源连续范围-carrier)
开放可信标准库的最小声明前置；任意用户扩展仍不支持，前端事实不等同于 SSA/native 验收。

`dyn` 是保留关键字，但对应的动态分发语法在 v1 不实现；v1 泛型与 interface 全部使用
单态化静态分发。异构集合可以显式用 `enum class` 包装各具体类型。

v1 也不提供 Kotlin/Java 风格的匿名内部类或 `object : Interface { ... }` object expression。
lambda 只实现函数类型这一个 callable 行为，不伪装成任意接口实例；单回调 API 应直接接受
函数类型，多方法或有字段的实现使用具名 class，简单包装优先使用上一节的接口委托。
匿名对象必须等 `dyn`、隐藏捕获布局、对象身份与逃逸所有权规则一并在 v2 设计后才能加入。

## AST `Span` 与恢复一致性

所有范围都是现有 UTF-8 字节半开区间，并来自同一 `SourceId`：

| 节点 | 合成范围 |
|---|---|
| identifier / 数值 / `Char` / 关键字字面量 / `this` | 对应 primary token |
| 未绑定引用 | `::` 起点至名称 token 终点 |
| 分组 | 左括号起点至右括号终点；缺右括号时至该组最后消费位置 |
| prefix | 运算符起点至 operand 终点 |
| cast / `is` / `!is` | lhs 起点至 `type_ref` 终点 |
| 其他 binary / assignment | lhs 起点至 rhs 终点 |
| member / bound reference | receiver 起点至名称 token 终点 |
| call / index | receiver 起点至闭合 `)` / `]` 终点；缺闭合符时至该 suffix 最后消费位置 |
| postfix `!!` | receiver 起点至 `!!` 终点 |
| postfix `?` | receiver 起点至真实 `?` 终点；保存 `question_span`，不反查或扩张既有 child |
| string | 开始引号起点至结束引号终点；恢复时至该字符串最后消费位置 |
| interpolation | `${` 起点至匹配 `}` 终点；恢复时至该插值最后消费位置 |
| error | 覆盖本次实际消费的错误区域；只有位于 stop token / EOF 且没有可消费 token 时可以为空 |

TypeRef 节点遵循以下唯一合成规则：

| 节点 | 合成范围 |
|---|---|
| qualified type | 从首段 `Identifier` 起，到末段 `Identifier` 终；若有 type arguments，则改为到匹配 `>` 终；若再有 nullable `?`，最终到该 `?` 终 |
| function type | 若有 `move`，从 `move` 起，否则从 `(` 起；到 return `type_ref` 终；参数模式已包含在各参数完整范围内 |
| function parameter | 若有模式，从真实 `own` / `borrow` / `inout` 起，否则从参数 `type_ref` 起；到参数 `type_ref` 终 |
| type arguments | 从 `<` 起到匹配 `>` 终；若实现不为它单建节点，该范围仍完整纳入所属 qualified type |
| TypeRef error | 与通用 error 相同：覆盖实际消费的错误区域；只有位于 stop token / delimiter / EOF 且没有可消费 token 时可以为空 |

函数类型 AST 的 `parameters` 保持源码顺序的参数列表；每项至少保存完整 `span`、参数模式标记（`mode_marker`）与唯一类型引用 `type_ref`。模式标记缺失表示默认的 `borrow`；显式模式标记保存 `own`、`borrow` 或 `inout` 及其精确 token `Span`，不得用独立状态制造“有模式无 Span”或“有 Span 无模式”的半状态。语义层统一映射为：默认或显式 `borrow` 对应 `Borrow` 模式，`own` 对应 `Value` 所有权模式，`inout` 对应 `Inout` 可变引用模式。参数名不进入函数类型 AST；类型身份比较规范化后的语义模式，而不是源码写法差异。

所有空 Error TypeRef / Expression 都位于下一 non-trivia boundary token 的起点（EOF 则为
EOF offset），但**零宽插入范围不扩大父节点**。父函数类型参数、value parameter 或
CallArgument 的结束位置只取本构造最后实际消费的非 trivia / invalid token 终点；若没有
这样的 token，父节点才可与空 error 同为空范围。因而 `(borrow /*c*/ ,) -> R` 的空 TypeRef
位于逗号起点，而参数 Span 仍只到真实 `borrow` 终；`fun f(borrow x: /*c*/ ,)` 只到真实 `:` 终，
`f(name = /*c*/ )` 的 argument 只到真实 `=` 终。trivia 本身既不扩张父 Span，也不被伪装成
错误 token；child 的零宽插入点可以位于 parent 半开范围终点之后，这是恢复元数据，不表示
父节点消费了中间 trivia 或 boundary。

缺失泛型 `>`、函数参数 `)`、`->` 后返回类型或其他 TypeRef delimiter 时，恢复节点止于本构造
最后实际消费位置，不得越过外层 stop token 或 delimiter。所有表达式与 TypeRef 合成范围都
不得用不存在的 token 伪造超出已消费输入的坐标。

函数类型参数模式后的恢复复用现有 expected type reference：`own` / `borrow` / `inout` 后若遇当前参数 `,`、所属
`)`、调用方 TypeRef stop 或 EOF，则在该边界建立空 TypeRef error 并保留边界；遇其他不能
开始 `type_ref` 的 token 时消费到同一组边界前，Error 只覆盖实际消费区域。连续第二个模式
不是新的参数，而是当前参数的错误区域：保留首个模式，消费后续连续模式，并对每个多余
token 发 `duplicate parameter mode`；主 `Span` 精确覆盖该多余 mode token，固定消息为
`duplicate parameter mode`。该类别在现有 L0032 后使用 `L0039`，与调用实参自己的
duplicate-mode 类别不同。现行语言不为函数类型引入空项、缺 separator 或 trailing
comma 的新接受形式，既有 TypeRef list 恢复继续适用。所有路径单调前进，单个函数类型保持
`O(n)`。

调用点类型实参必须同步支持函数类型参数模式；合法的 `f<(borrow T) -> R>()`、`f<(own T) -> R>()`、嵌套泛型中的模式函数类型以及对应失败候选，都必须按既有无副作用原则与整根 `O(n)` 约束精确解析，不得在正式 TypeRef 语法接受参数模式后因前瞻不足误回退为比较操作符。

## Phase 边界

| Phase | 规范职责 | 最低可验证结果 |
|---|---|---|
| 0 | Cargo workspace、索引式 AST、诊断与 fixture 骨架 | workspace 和测试入口可检查 |
| 1 | Lexer、Parser 与错误恢复 | 正反例产生稳定 AST 或诊断 |
| 2 | 名称、类型、smart cast、穷尽性与结构能力 | compile-pass/fail 与 typed facts |
| 3 | 所有权、借用、capture 与析构计划 | 拒绝非法 move/loan 并发布所有权事实 |
| 4 | typed SSA、LLVM、本机目标与调试信息 | 生成并运行本机程序 |
| 5 | 以 Koven 源码实现的最小标准库 | 标准库源码和 native 行为通过 |
| 6 | project、CLI、LSP、formatter 与编辑器 grammar | 工具有独立可重复验收 |

跨 Phase 功能只实施依赖完备且获授权的部分。保留关键字或候选设计不等于授权提前实现；v2 动态分发与 Shareable、v3 协程、v4+ 自举及未排期语义均不属于现行版本。

具体测试选择与并行方式见 [测试与分层验收](../development/testing.md)；上表规定阶段产物，
不要求每个实施切片重复执行全量测试。

## v0.40 迁移与未完成边界

本版本在真实 v0.39（已含 String.clone、Parser 澄清及 Compiler Contracts 分离）的本地
整合基线上启用以下三项已批准规则。完整前版已归档，来源与机械变换见
[迁移账本](../archive/migrations/v0.40-enablement.md)。规范启用本身不构成main合并、PR CI
或编译阶段验收的证明；当前实现和已有交付分别见[Guide覆盖账本](../architecture/guide-conformance.md)
与[演进实施账本](../specs/evolution-status.md)，不以迁移时快照推断今日完成状态。

| 受影响位置 | 迁移与权威入口 |
|---|---|
| 调用处 `f(borrow x)` / `f(name = borrow x)` | 删除调用处 marker，使用 `f(x)` / `f(name = x)`；声明处 Borrow 契约不变，见[调用实参](07-calls-lambdas-closures.md#typed-call-argument) |
| 超界或负移位位数 | 按[移位规则](04-expressions-operators.md#整数具名位运算与移位)核对屏蔽后的结果；两个 operand 的同型整数约束保持，不改为 `Int` count |
| 用户 `deinit` | 按[成员契约](08-class-family-members.md#deinit-成员语法与资源析构契约)核对 body / 字段清理顺序与只读 `this`；双轨析构时机不变 |

- Phase 1 必须在删除实参 Borrow marker 后保留普通 `borrow` Identifier、声明 marker 和
  `&` 的精确 Span/恢复边界；不能以“语义自动借用”继续接受旧调用语法。
- Phase 2/3 须分别发布参数契约与 `deinit` receiver/清理事实；Phase 4 只消费已验证事实。
- 字符串按最新决定改为 clone-first；Str/toString 规范切换延后。既有 `String` 字面量、
  const、拼接、内容比较与 ADR-0018 保持，不要求旧 `String` 字面量源码迁移为 Str。
- interpolation、nullable 文本 native 表示和此前延后的能力保持原边界；不扩大异常展开、
  资源分类或双轨 drop 规则。const 的具名位运算资格按[封闭白名单](05-declarations-callables.md#363-封闭-const-expression-与求值失败)
  判断；规范列入白名单不表示 const evaluator 或 native 已验收。clone 实施验收在独立切片中进行。
- [Box 投影/拆箱](11-copyability-layout-construction.md#内建-box-身份与实参边界)和
  [lambda body 分隔](07-calls-lambdas-closures.md#lambda-literal)为规范合同；各自后续实施
  必须单独验收，不能从递归 Box 构造/析构或 ordinary block 的定向证据推定已支持。

## `const val` 的阶段交接

Phase 1 保留普通 expression AST；Phase 2 根据[关联常量与封闭求值](05-declarations-callables.md#36-无运行时存储的关联常量与封闭求值)
发布常量选择、依赖图、值和 use facts；Phase 3 发布逐次物化的 ownership/drop/capture facts；
Phase 4 只消费已验证产物生成 scalar/Char constant 或 String literal owner。
常量声明没有运行时初始化；缺少对应阶段 facts 的产物不得进入下游。

单文件与 project 通过共同 compilation-unit 管线验收同一阶段合同；在相同声明、等价源码集合
和环境下，结果必须一致，模式造成的差异作为缺陷跟踪。typed const capability 仍须由
ownership/codegen 显式消费，不能让基础能力绕过阶段证明。规范启用不表示这些阶段已经实现。

## Nullable 的阶段交接

Phase 2 发布稳定 subject、剩余域、alternative 交集及 assertion Abort descriptor；
Phase 3 消费这些事实发布 view/extraction、move/loan/drop 与 branch join 事实；
Phase 4 只消费已验证产物，不重新解释条件或推导所有权。

Nullable flow 与 extraction 的 frontend facts/ownership 适用于所有已接受的 nullable 类型；native 实施按表示分批推进，首轮覆盖
ADR-0017 已支持、且由 owned whole-root/temporary 承载的普通 class、`Box`、`Rc` pointer-like
nullable。pointer-like Borrow/Inout/field/element subject 的 proof lowering 等待 nullable-place/
loan branch ADR，不能交给 owner-only `NullableBranch`；这不反向否定其 frontend 合法性。
scalar/value/enum/String/顺序容器等 inline/tagged nullable 在独立 SSA/LLVM ABI ADR 接受后由后继 Spec 接入；
Elvis、safe call、`as?`、nullable function value、条件借用结果和跨 nullable 的 place-return
也继续延后。普通确定借用 nullable 存储与条件借用结果不同；v0.42 的普通结果合同见
[§28](10-ownership-borrowing-drop.md)，阶段接线依照 [ADR-0029](../adr/accepted/0029-ordinary-borrow-result-continuation.md)。
这些规定不允许后端凭表示猜测接线。

顺序迭代的 typed/ownership 与首轮 native source 边界见[§37.4](12-collections-destructuring.md#374-irphase-交接与非目标)；规范启用不表示阶段实现已完成。

---

## 规范性 Litmus 程序集

本节定义一组覆盖 Koven v1 核心特性的规范性 Litmus 源码集，作为语言设计一致性、前端检查与端到端编译验收的标准样例。

### Litmus 1: 基础函数与局部变量

演示包声明、导入、表达式体与块级函数、不可变/可变局部变量及基本类型运算：

```kotlin
package demo.basic

fun add(a: Int, b: Int): Int = a + b

fun compute(x: Int): Int {
    val factor: Int = 2
    var result: Int = add(x, factor)
    result = result + 10
    return result
}
```

### Litmus 2: 换行分句与表达式续行

演示换行敏感的语句边界、行内分号分隔以及二元运算符跨行续行：

```kotlin
package demo.syntax

fun statements(): Unit {
    val a = 1
    val b = 2
    val c = a +
        b * 3
    val d = 10; val e = 20
}
```

### Litmus 3: 控制流与循环结构

演示值语境/语句语境 `if-else`、`while` 循环、无条件 `loop` 及 `break` / `continue`：

```kotlin
package demo.control

fun classify(n: Int): Int {
    val sign = if (n > 0) 1 else if (n < 0) -1 else 0
    var count = 0
    while (count < n) {
        count = count + 1
        if (count == 5) break
    }
    loop {
        if (count <= 0) break
        count = count - 1
    }
    return sign
}
```

### Litmus 4: 枚举类型与穷尽 when 匹配

演示带有 payload 的 `enum class`、封闭域穷尽 `when` 匹配与自动 smart-cast：

```kotlin
package demo.enums

enum class Shape {
    Circle(radius: Int),
    Rectangle(width: Int, height: Int),
    Point
}

fun area(s: Shape): Int {
    return when (s) {
        is Shape.Circle -> 3 * s.radius * s.radius
        is Shape.Rectangle -> s.width * s.height
        Shape.Point -> 0
    }
}
```

### Litmus 5: 类、值类与伴随对象

演示引用类、内联 `value class`、成员函数与 `companion` 关联成员：

```kotlin
package demo.oop

class Counter(var count: Int) {
    inout fun increment(): Unit {
        count = count + 1
    }
}

value class Meter(val value: Int) {
    fun toCentimeters(): Int = value * 100
}

class SystemConfig {
    companion {
        const val TIMEOUT_MS: Int = 5000
    }
}
```

### Litmus 6: 泛型、接口与单态化

演示泛型参数、接口抽象契约、显式覆盖以及编译期静态单态化：

```kotlin
package demo.generics

interface Printable {
    fun printSelf(): Unit
}

class Container<T : Copyable>(val item: T) : Printable {
    override fun printSelf(): Unit {
        // 单态化实现
    }

    fun get(): T = item
}

fun <T> identity(own value: T): T = value
```

### Litmus 7: 线性所有权与移动语义

演示默认移动语义、`Box<T>` 堆分配与确定性作用域析构（ASAP drop）：

```kotlin
package demo.ownership

class Resource(val id: Int)

fun consume(own r: Resource): Unit {
    // r 在所有权转入后，于函数退出时执行析构
}

fun lifecycle(): Unit {
    val r1 = Resource(1)
    val r2 = r1 // 所有权移动，r1 不再可用
    consume(r2)
}
```

### Litmus 8: 借用检查与在位可变引用

演示只读借用（`borrow`）、显式在位引用（`inout` / `&`）与别名排斥：

```kotlin
package demo.borrowing

class Node(var value: Int)

fun inspect(borrow n: Node): Int = n.value

fun update(inout n: Node, delta: Int): Unit {
    n.value = n.value + delta
}

fun test(): Unit {
    var node = Node(42)
    val v = inspect(node)
    update(&node, 10)
}
```

### Litmus 9: 空安全、流类型与非空断言

演示可空类型 `T?`、基于分支的事实收窄（smart-cast）与显式非空断言操作符 `!!`：

```kotlin
package demo.nullability

fun process(own name: String?): Int {
    if (name != null) {
        // 流类型收窄为非空 String
        return 1
    }
    val fallback: String? = name
    val forced: String = fallback!!
    return 0
}
```

### Litmus 10: 函数类型与闭包捕获

演示带有借用模式标注的高阶函数、尾随 lambda 语法与闭包环境：

```kotlin
package demo.functional

fun applyTwice(x: Int, f: (borrow Int) -> Int): Int {
    return f(f(x))
}

fun testClosure(): Int {
    val base = 10
    val addBase: (borrow Int) -> Int = { y -> base + y }
    return applyTwice(5, addBase)
}
```

### Litmus 11: 顺序集合遍历与结构解构

演示顺序容器迭代 `for`、借用遍历与解构绑定：

```kotlin
package demo.iteration

fun sumElements(): Int {
    val numbers: List<Int> = listOf(1, 2, 3, 4, 5)
    var sum = 0
    for (i in numbers) {
        sum = sum + i
    }
    return sum
}
```

### Litmus 12: 关联常量与标准库互操作

演示位运算软关键字（`shl`、`or`）、关联常量访问以及标准库 `println` 调用；
常量初始化遵循[常量表达式白名单](05-declarations-callables.md#363-封闭-const-expression-与求值失败)中的具名位运算规则：

```kotlin
package demo.interop

class BitMasks {
    companion {
        const val READ: Int = 1 shl 0
        const val WRITE: Int = 1 shl 1
    }
}

fun main(): Unit {
    val mask = BitMasks.READ or BitMasks.WRITE
    println("Mask initialized")
}
```


## v0.41 澄清与未完成边界

本版本完整继承 v0.40，仅按用户明确决定澄清 expected move literal 合同；规则真源为
[类型与泛型](03-types-generics.md#expected-typelocal-与-lambda)，不新增 named Function 转换。
[迁移账本](../archive/migrations/v0.41-enablement.md)保全启用记录与旧版快照。
前端接受性、capture/loan/drop 与 SSA/LLVM/native 仍需分别验收；规范启用不是实现完成。

## v0.44 启用边界

本版完整继承 v0.43，仅新增封闭 if/when join、简单变量普通赋值 Unit 与事实失效、保守
while true facts、IntRange/LongRange 与 in/基本 for、八整数 checked 转换、插入序 Map
借用遍历及 MutableMap.consume 只读移交。具体规则只由相应领域页定义。
未完成的类型、所有权、SSA 或 native 路径必须结构化拒绝，不能伪造事实或把 Deferred
当成功；版本启用不等于全部实现、资源验收或 native 通过。两模式的一致性须按下述 v0.45 边界验收。
不启用 Abort 输出保证、subject 驱动 enum case 类型推断、顶层 runtime val/var 禁用，
亦不附赠可变 capture、borrow var、FFI/unsafe、并发、N1b 或一般泛型 lambda 结果推导。


## v0.45 启用边界

v0.45 完整继承 v0.44，仅启用[单文件 Unit 与 import/root 合同](02-names-files-packages.md#单文件输入与共同名称解析)，
并统一单文件与 project 的名称、类型、所有权和代码生成管线。入口选择仍由
[driver 合同](13-program-runtime-standard-library.md#conventional-main)区分；选中同一声明后，
等价的实际源码集合和环境必须获得相同的接受/拒绝、诊断和程序可观察结果。
环境等价不表示所有名称自动 import，不额外启用 `Pair`/`Result` prelude 或其他标准包。

迁移时，以前单文件忽略的 import 现在参与解析；不存在的 import 报错，显式
`koven.algorithms` import 生效。原合法程序的能力不能通过改成两模式共同拒绝来“对齐”；
诊断次序、类别和来源差异也不能只比较是否成功而忽略。具体诊断仍以各领域规则为准。

切换前必须固定并持续扩展经安全筛选的普通源码回归集合，分别记录两模式不一致数和
`InvalidSsa` 数，二者均降至零；保留原成功能力和真实失败样例，不删除测试、缩小源集合
或隐藏差异来满足门槛。该一致性不要求内部 ID 或 SSA 文本逐字相等；verifier、资源身份与
动态释放证据仍各自验收。规范正式启用和实现切换完成分别记录，未完成路径继续记缺陷。

## v0.46 启用边界

v0.46 完整继承 v0.45，仅启用下列规则；具体规则只由相应领域页定义：

| 规则 | 领域页 |
|---|---|
| 错误模型、abort 输出合同、`Result` 必须被使用、`Result` 进入内建环境 | [空安全与错误值](09-nullability-errors.md)、[名称与 Package](02-names-files-packages.md#标准环境与允许加载的标准库源) |
| checked 运算变体、`toXxxOrNull`、字符串插值 | [表达式与运算符](04-expressions-operators.md) |
| `Equatable`、`Hashable`、`Display`、`Comparable` 与 `==` 操作数规则 | [类型与泛型](03-types-generics.md#值语义能力) |
| 顶层与关联命名空间只接受 `const val` | [声明与 Callable](05-declarations-callables.md#顶层与关联命名空间的值声明) |
| 非逃逸闭包可变捕获 | [调用、Lambda 与 Closure](07-calls-lambdas-closures.md#mutating-closure) |
| `companion { }` 语法 | [Class Family 与成员](08-class-family-members.md#companion-与关联成员) |
| value class 按名解构、`getOrNull` | [Copyable、布局与构造](11-copyability-layout-construction.md#局部结构化解构)、[集合、索引与解构](12-collections-destructuring.md) |
| `main` 返回 `Result`、退出码、受限线程与 channel | [程序、Runtime 与标准库](13-program-runtime-standard-library.md) |

unsafe、`extern "C"` 与 `RawPtr` 草图移到 [proposals](../proposals/unsafe-and-ffi-boundary.md)，不再是 v1 的语言承诺。

v0.46 本身不启用 `exitProcess`、文本 API 与文件/标准输入输出、`Pair`/`to`、集合高层 API、MoveOnly enum
消费式匹配、共享内存并发、静态不可变存储，也不改变 v0.45 的两模式一致性要求。
规范启用不表示上述规则已经实现：未实现的路径必须结构化拒绝，不能伪造事实或把 Deferred
当成功；新诊断码由实施各项的 Spec 分配。

## v0.47 启用边界

v0.47 完整继承 v0.46，仅增加 [Guide13 文本与同步 IO](13-program-runtime-standard-library.md#文本字节与严格解析)
及 [Guide02 标准源](02-names-files-packages.md#标准环境与允许加载的标准库源)的对应可见性；
[Guide05](05-declarations-callables.md)仅允许本版枚举的可信标准 String Borrow 扩展，N1a 与用户扩展边界保持。
String 字节长度上限、checkedPlus、UTF-8 序列起点和解析错误优先级以 Guide13 为唯一语义真源。
本版不启用 exitProcess、显式可关闭流 owner、StringBuilder、未列出的文本／网络 API、公开 FFI 或新的异常模型；
这些后继目标不因本版便利函数完成而取消。三个示范程序的产品上限与格式不属于语言容量规则。
规范启用不表示 API 已实现；公共逻辑仍归 Koven 标准源，最小 runtime 处理必要边界。
各实现 Spec 必须分别验证单文件/project 的正常与错误路径、owner/loan/资源清理及目标宿主行为。

## v0.48 启用边界

v0.48 继承 v0.47。Map 的二元 `in` 和 `!in` 按 [Guide 12](12-collections-destructuring.md#map--mutablemap-键值容器所有权规范)
先求值键，随后求值右侧 Map，以同一共享借用查询返回存在性。实现验收覆盖正常和提前退出时的
两入口行为、求值次数与临时值清理。其他形式沿各自已经启用的规则。

## v0.49 启用边界

v0.49 继承 v0.48。[Guide 09](09-nullability-errors.md#resultt-e-与-postfix-)规定不同成功类型的
`Result` 使用同一个精确错误类型。Phase 2 核对 operand、最近 callable 和错误类型。活动 `Err`
的交付沿用普通 return 的所有权清理，向调用者返回目标类型的 `Err`。语法与求值次数沿用原规则。

## v0.50 启用边界

v0.50 继承 v0.49。[Guide 12](12-collections-destructuring.md)启用 `Array`、`List` 和 `MutableList`
对 Copyable 元素的 `getOrNull`。Phase 2 检查参数和元素能力，后续阶段沿用现有 Borrow 和复制义务。

## v0.51 启用边界

[标准 Pair](02-names-files-packages.md#标准-pair)的可信身份和
[中缀 `to`](04-expressions-operators.md#标准-pair-构造运算符)的构造目标由 Phase 2
确定。Phase 3 沿普通构造契约交付操作数与清理事实，Phase 4 消费这些事实。
[Path.join](13-program-runtime-standard-library.md#pathjoin-词法拼接)的公开签名与可信源码
接入 Phase 2/5，原生构造与调用按 Phase 4 验收。两条线均用单文件与项目验证现有原始探针。

## v0.52 启用边界

[顶层函数引用](07-calls-lambdas-closures.md#顶层函数引用)在 Phase 2 确定唯一
目标和普通函数类型，Phase 3/4 复用既有具名函数来源与裸函数值交付。
原样 `q03_fn_ref` 使用单文件与项目共同验收。


## v0.53 启用边界

[无库缓冲的 stdout](13-program-runtime-standard-library.md#无库缓冲的-stdout)沿现有标准源导入、
`Result<Unit, IoError>` 与共享 String 读取合同。Phase 4/5 的定向验收覆盖正常字节、写入顺序、
空写、flush 和宿主写入失败的分类。

## v0.54 启用边界

v0.54 继承 v0.53。[`Float` 与 `Double` 的 Display 文本](03-types-generics.md#float-与-double-的-display-文本)
同时约束 `toString()`、字符串插值和以 `Display` 上界实例化的泛型调用。实现验收覆盖两种位宽、
定点与科学形式的分界、最短往返数字、零与非有限值，以及单文件与项目两个入口。

## v0.55 启用边界

v0.55 继承 v0.54。[无库缓冲的 stderr](13-program-runtime-standard-library.md#无库缓冲的-stderr)沿 stdout 的
标准源导入、`Result<Unit, IoError>` 与共享 String 读取合同。Phase 4/5 的定向验收覆盖正常字节、与 stdout
各自的写入顺序、空写、flush 和宿主写入失败的分类。

## v0.56 启用边界

v0.56 继承 v0.55。[基础数学 `koven.math`](13-program-runtime-standard-library.md#基础数学-kovenmath)经显式导入的
标准源提供；Phase 4/5 的定向验收覆盖每个重载的普通值、整数 `MIN_VALUE` 的 abort 与 `checkedAbs`、
浮点 NaN、`±0.0`、无穷与半数取偶，单文件与项目入口逐字节一致。

## v0.57 启用边界

v0.57 继承 v0.56，[constructor 类型实参推导](11-copyability-layout-construction.md#类型实参与受控-expected-result-推导)
先采用独立、完整的同 root expected type，再由 operand 推导。Phase 2 的定向验收覆盖 expected type 定型字面量
operand、可空 expected type、expected 与 operand 冲突时 operand 上的 L0084，以及无 expected 时冲突 operand 的 L0144。

## v0.58 启用边界

v0.58 继承 v0.57，[const 类型](05-declarations-callables.md#362-const-类型值与重新物化)增加 `Float`/`Double`。
Phase 2 的定向验收覆盖
浮点常量值域与 L0155/L0156 边界，Phase 3/4 覆盖 `-0.0` 等位模式的双入口物化。

## v0.59 启用边界

v0.59 继承 v0.58，[浮点与整数之间的显式转换](04-expressions-operators.md#整数-range-与显式整数转换)
启用。Phase 2 验收覆盖 28 组转换身份与浮点 OrNull，以及 `toByte`/`toShort`/`inv`/`toFloatOrNull` 的 L0080；
Phase 4 双入口覆盖向零截断、NaN/无穷/越界的 null 与 Abort，以及就近偶数舍入。

## v0.60 启用边界

v0.60 继承 v0.59，[Char 码点](04-expressions-operators.md#整数-range-与显式整数转换)启用。Phase 2 验收覆盖
`c.code`、`Char(code)`、`toCharOrNull()` 的转换身份，以及 `toInt`/`toChar`/非 Int OrNull 的 L0080 与
非 Int 实参的 L0084；Phase 4 双入口覆盖码点往返、代理区与越界的 null 和 Abort。

## v0.61 启用边界

v0.61 继承 v0.60，[整数字面量随对侧定型](03-types-generics.md#相容字面量与运算符)启用。Phase 2 验收覆盖左右对称、
负号字面量、范围诊断与跨族/浮点仍为 L0085；Phase 4 双入口覆盖 Long/Short/UByte 的运算与比较结果。

## v0.62 启用边界

v0.62 继承 v0.61，[`koven.text` 字节级查询与 `parseInt`](13-program-runtime-standard-library.md) 启用。
Phase 4 双入口覆盖多字节文本的前后缀、字节偏移、空模式与 `parseInt` 的边界和三类错误。

## v0.63 启用边界

v0.63 继承 v0.62，仅同步 [Box 访问面](11-copyability-layout-construction.md)与 [case 类型测试实参](06-blocks-control-flow.md)措辞。
Phase 4 双入口覆盖只读投影、消费拆箱、无实参 case 推断，`check` 覆盖 L0134、L0131 与 L0106。

## v0.64 启用边界

v0.64 继承 v0.63，仅统一 [Guide 07 参数模式表](07-calls-lambdas-closures.md)与 Guide 13 的 `thread` 结果类型为 `T`；
线程未实现，无新增 Phase 4 验收。

## v0.65 启用边界

v0.65 继承 v0.64，仅把受限线程 API 的名称来源从“预声明”改为标准 package `koven.concurrent` 的显式 import；
线程未实现，无新增 Phase 4 验收。

## v0.66 启用边界

v0.66 继承 v0.65，统一 Guide 03 的泛型 bound 规则并登记 L0161；`Equatable` bound 由 SPEC-0896 的 project 回归验收，
无新增 conformance 探针。

## v0.67 启用边界

v0.67 继承 v0.66，[`koven.text`](13-program-runtime-standard-library.md) 启用 `trim`/`trimStart`/`trimEnd`。
Phase 4 双入口覆盖 ASCII 与多字节空白、集合边界外的 U+0085/U+200B/U+2010/U+2030、全空白与空串，以及源 String 保持有效。

## v0.68 启用边界

v0.68 继承 v0.67，[`koven.text`](13-program-runtime-standard-library.md) 启用 `toCharArray`。
Phase 4 双入口覆盖一至四字节 scalar、空串，以及改写结果元素后源 String 不变。

## v0.69 启用边界

v0.69 继承 v0.68，[`koven.text`](13-program-runtime-standard-library.md) 启用 `StringBuilder` 与 `buildString`。
构造只在受信 text 标准源内发生；Phase 4 双入口覆盖多字节追加、`byteLength`、`clear` 后重用、`toString`
快照、Char 与全部数值重载、`inout` 转交，以及用户构造、复制和存储访问的拒绝。

## v0.70 启用边界

v0.70 继承 v0.69，[Guide 07 泛型推导](07-calls-lambdas-closures.md#泛型-callable-实例化与-overload-lambda-隔离)允许唯一
候选的无参 lambda 以尾值参与推导。Phase 2 覆盖普通与 `move` literal、与其他实参共同推导、Transferable 上界，
以及带参 lambda、jump 结尾和 overload 候选保持不推导。

## v0.71 启用边界

v0.71 继承 v0.70，[`Thread<T>`](13-program-runtime-standard-library.md#线程channel-与-move-closure) 归为
[资源类型](10-ownership-borrowing-drop.md)，未 join 的句柄按词法作用域逆序隐式 join。Phase 2–3 覆盖
`koven.concurrent` 的 import 来源、`thread` 推导与 Transferable、join 消费与资源归类；线程 lowering 不在本版启用范围。

## v0.72 启用边界

v0.72 继承 v0.71，[无 expected type 的无参 lambda](03-types-generics.md) 以尾值与 body 内 `return value`
的封闭 join 定型 `() -> R`，[泛型推导](07-calls-lambdas-closures.md#泛型-callable-实例化与-overload-lambda-隔离)
读取同一 R。Phase 2–4 覆盖只有 return、早退 return 与尾值汇合、裸 return、嵌套 lambda 隔离、混型 L0089、
只 abort 的 lambda 仍为 L0140，以及 `thread(move { ...; return v })`；无 expected 的 `return null` 仍为 L0083。
