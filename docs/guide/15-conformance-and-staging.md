# Koven v0.111：一致性、Phase 与实施边界

> **性质**：规范性语言规范 · **状态**：current（v0.111） · **读取时机**：判断规范权限、Phase 归属、实现门禁和明确非目标时 · **唯一真源**：本页

本页是现行 Koven v0.111 规范的一部分。规则正文优先于示例；未在本页定义的相邻概念通过链接转交给对应领域页面。

## 不支持自定义属性 Getter/Setter

真实 Kotlin 的 `val x: Int get() = ...` / `var y: Int set(value) { ... }`（自定义属性访问器）**在用户源码中不支持**，和用户源码中的扩展声明（Phase 2 报 L0176；可信标准源的扩展函数与无存储只读扩展属性见[可信扩展声明](05-declarations-callables.md#可信扩展声明)）一样列入“去掉的语法糖”清单：用户声明的属性访问始终直接对应存储字段，不允许拦截读写；可信标准源的只读扩展属性为无存储 getter 调用。原因：自定义访问器要求类型检查器处理访问器返回类型与声明属性类型的一致性校验、`field` 关键字访问底层存储等额外机制，复杂度收益比低，与“去掉语法糖、保留核心”的项目定位一致。

## 动态分发与匿名对象边界

N1a 只按[范围 carrier 合同](12-collections-destructuring.md#n1a-单来源连续范围-carrier)
开放可信标准库的最小声明前置；任意用户扩展仍不支持，前端事实不等同于 SSA/native 验收。

`dyn` 是保留关键字，但对应的动态分发语法在 v1 不实现；v1 泛型与 interface 全部使用
单态化静态分发。异构集合可以显式用 `enum class` 包装各具体类型。

v1 也不提供 Kotlin/Java 风格的匿名内部类或 `object : Interface { ... }` object expression。
lambda 只实现函数类型这一个 callable 行为，不伪装成任意接口实例；单回调 API 应直接接受
函数类型，多方法或有字段的实现使用具名 class，简单包装优先使用[接口委托](08-class-family-members.md#接口委托边界)。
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

## `const val` 的阶段交接

Phase 1 保留普通 expression AST；Phase 2 根据[关联常量与封闭求值](05-declarations-callables.md#无运行时存储的关联常量与封闭求值)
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
Elvis（`?:`）的语言规则见 [Elvis 运算符 `?:`](09-nullability-errors.md#elvis-运算符-)，其 Phase 4 lowering 当前已按 SPEC-0920/0921/0922 覆盖顶层/块/语句 `if`/无 subject `when` 内的 owned `String?` 与无参普通 `class?` 汇合，循环体/lambda/带 subject `when`/值位 `if`/资源负载等位置继续分批接入。safe call（[v0.76 启用边界](#v076-启用边界)另列已接入部分）、`as?`、nullable function value、条件借用结果和跨 nullable 的 place-return
继续延后。普通确定借用 nullable 存储与条件借用结果不同；普通借用结果合同见
[普通借用结果与显式局部绑定](10-ownership-borrowing-drop.md#普通借用结果与显式局部绑定)，阶段接线依照 [ADR-0029](../adr/accepted/0029-ordinary-borrow-result-continuation.md)。
这些规定不允许后端凭表示猜测接线。

顺序迭代的 typed/ownership 与首轮 native source 边界见[IR/Phase 交接与非目标](12-collections-destructuring.md#irphase-交接与非目标)；规范启用不表示阶段实现已完成。

---

## 规范性 Litmus 程序集

本节定义一组覆盖 Koven v1 核心特性的规范性 Litmus 源码集，作为语言设计一致性、前端检查与端到端编译验收的标准样例。

### Litmus 1: 基础函数与局部变量

演示包声明、表达式体与块级函数、不可变/可变局部变量及基本类型运算：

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

演示普通 `class` 的默认移动语义、参数模式标注（`own`）与确定性作用域析构（ASAP drop）：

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

演示带有借用模式标注的高阶函数、lambda 表达式与闭包环境：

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

演示顺序容器迭代 `for` 与借用遍历绑定（顺序容器解构绑定及局部 `val` 解构见[集合、索引与解构规则](12-collections-destructuring.md)）：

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
常量初始化遵循[常量表达式白名单](05-declarations-callables.md#封闭-const-expression-与求值失败)中的具名位运算规则：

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


## v0.44 启用边界

历史里程碑边界已冻结归档，完整正文与验收依据见 [v0.44 归档](../archive/guides/v0.44/15-conformance-and-staging.md#v044-启用边界)与[启用账本](../archive/migrations/v0.44-enablement.md)。

## v0.45 启用边界

v0.45 启用[单文件 Unit 与 import/root 合同](02-names-files-packages.md#单文件输入与共同名称解析)，并统一单文件与 project 的名称、类型、所有权和代码生成管线；入口选择仍由 [driver 合同](13-program-runtime-standard-library.md#conventional-main)区分，选中同一声明后等价的实际源码集合和环境必须获得相同的接受/拒绝、诊断次序/类别/来源与程序可观察结果（原合法程序的能力不能通过改成两模式共同拒绝来“对齐”）。

**生产入口切换强制验收门槛**（由 [SPEC-0341](../specs/active/0341-shared-lowering-core.md) 持续追踪）：切换前必须固定并持续扩展经安全筛选的普通源码回归集合，分别记录两模式不一致数和 `InvalidSsa` 数，二者均降至零；保留原成功能力和真实失败样例，不得删除测试、缩小源集合或隐藏差异来满足门槛。该一致性不要求内部 ID 或 SSA 文本逐字相等；verifier、资源身份与动态释放证据仍各自验收；规范正式启用和实现切换完成分别记录，未完成路径继续记缺陷。完整历史上下文见 [v0.45 归档](../archive/guides/v0.45/15-conformance-and-staging.md#v045-启用边界)与[启用账本](../archive/migrations/v0.45-enablement.md)。

## v0.46 启用边界

历史里程碑边界已冻结归档，完整正文与验收依据见 [v0.46 归档](../archive/guides/v0.46/15-conformance-and-staging.md#v046-启用边界)与[启用账本](../archive/migrations/v0.46-enablement.md)。

## v0.47 启用边界

历史里程碑边界已冻结归档，完整正文与验收依据见 [v0.47 归档](../archive/guides/v0.47/15-conformance-and-staging.md#v047-启用边界)与[启用账本](../archive/migrations/v0.47-enablement.md)。

## v0.72 启用边界

v0.72 继承 v0.71，[无 expected type 的无参 lambda](03-types-generics.md) 以尾值与 body 内 `return value`
的封闭 join 定型 `() -> R`，[泛型推导](07-calls-lambdas-closures.md#泛型-callable-实例化与-overload-lambda-隔离)
读取同一 R。Phase 2–4 覆盖只有 return、早退 return 与尾值汇合、裸 return、嵌套 lambda 隔离、混型 L0089、
只 abort 的 lambda 仍为 L0140，以及 `thread(move { ...; return v })`；无 expected 的 `return null` 仍为 L0083。

其余历史版本（v0.40–v0.43、v0.48–v0.71）的迁移与启用边界均保留于各自归档快照中，见[历史规范索引](../archive/guides/README.md)与 [Archive](../archive/README.md)。

## v0.73 启用边界

v0.73 继承 v0.72，[局部结构化解构](11-copyability-layout-construction.md#局部结构化解构)的源类型为 `Nothing` 时由
Phase 2 以 L0172 拒绝，不再推迟为最终准入的 L0165。Phase 2 覆盖全分支 `return` 的 `if`/`when` 与返回
`Nothing` 的调用作为解构 initializer；普通局部 `val`/`var` 的全分支终止 initializer 仍合法并使函数末尾不可达。

## v0.74 启用边界

v0.74 继承 v0.73，[局部结构化解构](11-copyability-layout-construction.md#局部结构化解构)的 L0172 从 `Nothing` 扩展到
其余内建类型、未定型整数字面量、可空类型与函数类型；其余内建泛型类型（容器、`Box`/`Rc`、`View`/`Thread`/`Sender`/`Receiver`）、类型参数、enum case 与非 `value class`
名义类型仍保留 deferred。Phase 2 覆盖 compilation-unit 两入口与旧单文件入口。

## v0.75 启用边界

v0.75 继承 v0.74，为[便利文件读写](13-program-runtime-standard-library.md#便利文件读写)补全错误分类：
`operation` 为函数全名、`path` 持有原路径，检查顺序为 NUL、负上限、宿主失败、内容超限与非法 UTF-8；
宿主 errno 按表分类，EINTR 重试。Phase 2 覆盖标准源授权，Phase 4/5 覆盖 native 读写。`Directory.list`
仍待实现。

## v0.76 启用边界

v0.76 继承 v0.75，定义[安全调用 `?.`](09-nullability-errors.md#安全调用-)并新增 L0175。Phase 2 覆盖可空与不可空
名义 receiver 的 `Copyable` 字段定型与 MoveOnly 字段的 L0175；Phase 4/5 接入具名 owned 局部与共享 Borrow
形参作 receiver 读取 `Copyable` 存储字段（可空形参限普通 `class`；含作为 Elvis 左操作数）。临时 receiver、
智能窄化后的 receiver、方法调用 `?.` 与链式 `?.` 的定型或 native 接线仍待后继 Spec。

## v0.77 启用边界

v0.77 继承 v0.76，定义 [enum payload 的消费式匹配](10-ownership-borrowing-drop.md#enum-payload-的消费式匹配)，不新增语法与诊断码。
Phase 3 覆盖 owned 局部与 `own` 形参 subject 在 `is` 窄化后读取 MoveOnly payload 时整体消费 subject（兄弟 payload 上的
loan 同样冲突，`when` 之后 maybe-moved 报 L0131）；Phase 4/5 接入同一形态的 native 取出，其余 MoveOnly payload 当场
drop。多层 payload 路径与 `this` subject 的移出仍报 L0132；分支内移动资源类型 owner 仍受既有资源生命周期边界限制。

## v0.78 启用边界

v0.78 继承 v0.77，让标准错误类型 `koven.io.IoError`、`koven.text.TextError` 与 `koven.text.ParseError`
实现预声明接口 `Display`，文案见[文本字节与严格解析](13-program-runtime-standard-library.md#文本字节与严格解析)与
IoError 合同；不新增语法与诊断码。三者因此可作 `main(): Result<Unit, E>` 的错误类型并满足 `<T : Display>`
上界。Phase 2 覆盖标准源的 `Display` 准入；Phase 4/5 覆盖格式化与 Result 进程入口的 stderr 输出。
`IoError.toString()` 不含可空 `path`。

## v0.79 启用边界

v0.79 继承 v0.78，启用[网络 owner 与 `koven.net`](13-program-runtime-standard-library.md#网络-owner-与-kovennet)
的最小表面：`IpAddr`、`SocketAddr`、`NetErrorKind`、`NetError` 与 `TcpListener` 的 bind、localAddr、close。
socket 系统调用只经 runtime 平台适配层，不开放用户 FFI。TCP 连接与读写、UDP、主机名解析、IPv6 scope
与超时不在本版；只在部分分支 close 的 owner 仍按现行所有权规则处理，本版不放宽。

## v0.80 启用边界

Phase 5 提供测试模式标准源，Phase 6 提供[用户项目测试](13-program-runtime-standard-library.md#用户项目测试)。沿用已授权的名称、类型、所有权和原生入口合同。

## v0.81 启用边界

v0.81 继承 v0.80。Phase 5 仅在[测试模式断言](13-program-runtime-standard-library.md#测试模式断言)
中增加可空值与内建 Result 的状态检查，沿用现行借用和析构规则。

## v0.82 启用边界

v0.82 继承 v0.81，补齐 `koven.io.stdin.readLine` 的错误归类，见[标准流与便利文件](13-program-runtime-standard-library.md#标准流与便利文件)：
负上限为 InvalidInput，宿主错误沿用便利文件的分类表，超限为 LimitExceeded，非法 UTF-8 为 InvalidEncoding，
`operation` 为 `stdin.readLine`、`path` 为 null；EINTR 自动重试，不产生 Interrupted。不新增语法与诊断码。
Phase 2 覆盖标准源授权，Phase 4/5 覆盖无库缓冲的逐行读取。`Directory.list` 仍未实现。

## v0.83 启用边界

本版启用[项目可见性](02-names-files-packages.md#跨文件可见性)和[本地项目模式](13-program-runtime-standard-library.md)。
Phase 2 消费显式依赖边与源码归属，Phase 3–5 沿用一次 validated unit 到单 object 的流程。

## v0.84 启用边界

v0.84 继承 v0.83。Phase 6 将[用户项目测试](13-program-runtime-standard-library.md#用户项目测试)扩展到带本地依赖的项目和工作区指定的单个成员。
沿用项目可见性、测试名称与位置、筛选、逐例进程隔离和 JSON Lines v1 报告合同。未启用工作区聚合测试。

## v0.87 启用边界

v0.87 继承 v0.84，在[网络 owner 与 `koven.net`](13-program-runtime-standard-library.md#网络-owner-与-kovennet)中启用
同步 TCP 流：`TcpStream` 的 connect、read、write、writeAll、shutdownWrite、localAddr、peerAddr、close 与
`TcpListener.accept`，并在 `NetErrorKind` 公开 ConnectionRefused、ConnectionReset 与 BrokenPipe。socket 系统调用
仍只经 runtime 平台适配层，不开放用户 FFI。UDP、主机名解析、IPv6 zone/scope、超时与取消、读半关闭和带范围
的写入重载不在本版；只在部分分支 close 的 owner 仍按现行所有权规则处理，本版不放宽。不新增语法与诊断码。

## v0.88 启用边界

v0.88 继承 v0.87，补齐 `koven.io.Directory.list` 的条目类型与错误归类，见[标准流与便利文件](13-program-runtime-standard-library.md#标准流与便利文件)：
新增公开 `DirectoryEntryKind`（File／Directory／Symlink／Other），`DirectoryEntry` 构造器公开；NUL 路径与负上限为
InvalidInput 且不访问宿主，宿主错误沿用便利文件的分类表（ENOTDIR 为 NotFound），超限为 LimitExceeded，非法 UTF-8
名字为 InvalidEncoding；`operation` 为 `Directory.list`、`path` 为调用者传入的目录。不新增语法与诊断码。
Phase 2 覆盖标准源授权，Phase 4/5 覆盖 native 目录枚举。

## v0.89 启用边界

v0.89 继承 v0.88：现有 N1a 范围扩展与 String 扩展统一为[可信扩展声明](05-declarations-callables.md#可信扩展声明)
（只限可信标准源；receiver 为标量、`String`、`Array`/`List`/`MutableList`/`View`；`borrow` receiver；owned 结果或 N1a carrier；
成员优先、显式 import 可见、receiver 结构精确匹配），用户源码声明扩展新增 L0176；唯一候选调用省略类型实参时，
lambda 结果按[两段式、源码顺序、不回溯](07-calls-lambdas-closures.md#范围与边界)补解类型实参。不新增语法；本版不发布新的
标准库扩展成员，扩展属性、`inout` receiver 与借用结果扩展不在本版。Phase 2 覆盖扩展准入、查找与推导，Phase 4/5 复用既有调用 lowering。

## v0.90 启用边界

v0.90 继承 v0.89：新增非空 [`mapOf(p1, ..., pn)` / `mutableMapOf(...)`](12-collections-destructuring.md#map--mutablemap-键值容器所有权规范)
（预声明构造；expected 流入直接写出的 `a to b`，否则首个完整 `Pair` 定型；先全部求值再按序插入，重复键替换键与值、位置不变、旧键值各析构一次）
与 [`koven.system.exitProcess(status: Int): Nothing`](13-program-runtime-standard-library.md#进程退出-kovensystemexitprocess)
（不跑析构、不 join、不额外刷新；Linux/macOS 观察低 8 位；`kovenc test` 中记为 `exited`）。不新增语法与诊断码。
Phase 2 覆盖构造定型与标准源授权，Phase 4/5 覆盖 Map 构造 lowering、进程退出原语与测试监督。非空 mapOf 的 native 构建依赖 E3 拆分泛型 value class，现已随 E3 交付，单文件与项目两个入口均可原生构建运行（见 [SPEC-0968](../archive/specs/0968-non-empty-map-of.md)）。

## v0.91 启用边界

v0.91 继承 v0.90：[可信扩展声明](05-declarations-callables.md#可信扩展声明)的 receiver 集合增加 `Map<K, V>`、`MutableMap<K, V>`；
`koven.algorithms` 发布[只读集合算法与高层基础 API](12-collections-destructuring.md#只读集合算法与高层基础-api)：
`Array`/`List`/`MutableList`/`View` 同签名的 `map`、`fold`（owned 交接，累加器暂限 `Copyable`）、`contains`、`indexOf`、`isEmpty`、`isNotEmpty`、
`forEach`、`forEachIndexed`、`any`、`all`、`none`、`count`，以及 `Map`/`MutableMap` 的 `isEmpty`、`isNotEmpty`、`forEach`、
`containsKey`（`contains` 的别名），并统一回调合同（Borrow 回调与元素、升序或插入序、短路、receiver 共享借用、回调内
`return` 只结束本次回调、Abort 不展开）。不新增语法与诊断码。顺序容器 `in`/`!in`、`MoveOnly` 累加器 `fold`、原地算法与
`first`/`last` 不在本版。Phase 2 覆盖 Map receiver 准入与标准源成员定型，Phase 3 覆盖回调与 receiver 借用，Phase 4/5 复用既有调用、
闭包与迭代 lowering。

## v0.92 启用边界

v0.92 继承 v0.91：顺序容器（`Array`/`List`/`MutableList`/`View`）新增编译器预声明的[包含性 `in`/`!in`](12-collections-destructuring.md#顺序容器包含性)
（无需 import；`T : Equatable`；左侧整数字面量随元素类型定型，Map `in` 的同一规则一并写明；先左后右各求值一次；按 `contains` 合同以 `==` 比较，浮点沿用 IEEE 754；可空容器不解包，报 L0084）；
`koven.math` 发布 `Double`/`Float` 的可信扩展 [`pow`](13-program-runtime-standard-library.md#基础数学-kovenmath)（浮点与 `Int` 指数各一重载，
特殊值按 C11 附录 F、与 Kotlin/JVM 不同，不 abort；`Float.pow(Int)` 经 `Double` 计算后收窄）。不新增语法与诊断码。`when` 分支条件中的顺序容器 `in`、扩展属性（`absoluteValue`、`sign`）与
`koven.time` 不在本版。Phase 2 覆盖包含性定型与 `pow` 的标准源授权，Phase 3 覆盖两侧借用，Phase 4/5 复用既有调用 lowering 并新增 `pow` runtime 入口。

## v0.93 启用边界

v0.93 继承 v0.92，在[网络 owner 与 `koven.net`](13-program-runtime-standard-library.md#网络-owner-与-kovennet)中启用
同步未连接 UDP：`UdpSocket` 的 bind、localAddr、sendTo、receiveFrom、close 与接收结果 `Datagram`（count、source、
truncated）。整报发送、空数组发出零长度数据报、截断只报 `truncated`、空接收数组为 InvalidInput 且不取走报文、
宿主已取走报文后来源不可表示时数组前缀可能已被覆盖。`NetErrorKind` 不追加 case。socket 系统调用（含数据报
socket 的创建与绑定、sendTo、receiveFrom）仍只经 runtime 平台适配层，不开放用户 FFI。连接式 UDP（connect、send、
receive、peerAddr）、组播与广播、IPv6 zone/scope、主机名解析、超时与取消、非阻塞与异步、地址复用等平台选项、
缓冲区大小调节、原报文长度、带范围的发送重载、批量收发与跨线程转移 socket 不在本版；只在部分分支 close 的
owner 仍按现行所有权规则处理，本版不放宽。不新增语法与诊断码。Phase 2 覆盖标准源授权与新增隐藏原语的签名，
Phase 3 覆盖 socket 借用与数组的共享／独占借用，Phase 4/5 新增数据报 socket 的 runtime 入口。

## v0.94 启用边界

v0.94 继承 v0.93，在[网络 owner 与 `koven.net`](13-program-runtime-standard-library.md#网络-owner-与-kovennet)中启用
NET3 的四项扩展：已连接 UDP `ConnectedUdpSocket`（connect、send、receive、peerAddr、localAddr、close；一次宿主
连接同时绑定与设定对端，对端拒绝以至多一次的 ConnectionRefused 提示报告）；`TcpStream.read`／`write`／`writeAll`、
`UdpSocket.sendTo` 与 `ConnectedUdpSocket.send` 的半开区间 `[start, end)` 重载（越界为 InvalidInput 且不调用宿主）；
主机名解析 `SocketAddr.resolve` 与 `TcpStream.connectHost`（宿主解析器、宿主顺序、去重、至多 64 个），
`NetErrorKind` 追加 HostNotFound；带 scope 的链路本地 IPv6 地址 `IpAddr.V6Scoped`（数字 scope，Display
`fe80::1%2`；scope 为 0、非链路本地地址带 scope 与链路本地地址不带 scope 均为 InvalidInput；地址查询与接收如实
返回宿主给出的 scope）。`IpAddr` 追加 case 使对它的穷尽 `when` 需要补 `is IpAddr.V6Scoped` 分支或 `else`。
socket 与解析器的系统调用（含已连接数据报 socket 的创建、已连接发送、区间读写与区间发送、主机名解析）仍只经
runtime 平台适配层，不开放用户 FFI。超时与取消（运行时已有私有入口，公开接口待 `koven.time.Duration`）、
非阻塞与异步、组播与广播、组播地址的 scope、flowinfo、地址文本解析与接口名查询、已连接 UDP 的断开、改连与
先绑定后连接、UDP 接收区间、反向解析与其他记录类型、服务名、Happy Eyeballs、解析缓存、按名字的 bind 与
sendTo、批量收发与跨线程转移 socket 不在本版；只在部分分支 close 的 owner 仍按现行所有权规则处理，本版不放宽。
不新增语法与诊断码。Phase 2 覆盖标准源授权、成员重载与新增隐藏原语的签名，Phase 3 覆盖 socket 借用与数组的
共享／独占借用，Phase 4/5 新增已连接数据报 socket、区间收发、解析与 scope 编码的 runtime 入口。

## v0.95 启用边界

v0.95 继承 v0.94，放开[循环体内的借用局部](10-ownership-borrowing-drop.md#循环体内的借用局部)：每轮在声明处
建立，按受限 last-use 或所在词法 scope 退出结束，各真实退出边（落尾、`continue`、`break`、`return`）先结束本轮
借用及其子 loan，本轮新建的借用不跨过所属循环的下一轮入口。`for` 循环 binding 作来源时首批只接受顺序容器的单名称
element binding 本身，新借用是本轮 element loan 的子 loan，source loan 保留到 provider 结束。条件建立、被闭包捕获、
可重绑定、来源不能证明，以及 Map 解构、value class 解构分量、element 投影与其他 provider 的 binding 作来源，继续
以 L0164 拒绝。不新增语法与诊断码；Phase 3 所有权检查（[SPEC-1021](../archive/specs/1021-loop-borrow-locals-r-loop.md)）与 Phase 4/5 所有权细化层原生 lowering（[SPEC-1022](../archive/specs/1022-e3-loop-borrow-locals-native.md)）均已接入，既有直线 no-carry 专用路径保持不变。

## v0.96 启用边界

v0.96 继承 v0.95：新增顶层只读[可信扩展属性](05-declarations-callables.md#可信扩展声明)语法
`val [type_params] R.name: T get() = e`（不新增关键字、不改词法器；`get` 仅在 `: type_ref` 后同行 `get(` 位置作上下文词，
`: type_ref` 与 `get(` 及 `)` 与 `=` 间允许 LF/CRLF/空行/注释续行、`;` 阻断；用户源码声明扩展属性一律在 Phase 2 报 `L0176`，
可信标准源越界报 `L0164`；读取 `receiver.name` 按成员优先、显式 import 与 receiver 精确匹配解析为一次 getter 调用并返回 owned 值）；
`koven.math` 发布 `absoluteValue` 与 `sign` 扩展属性；`koven.time` 发布 `Duration`（含 `Int`/`Long`/`Double` 单位扩展属性、
`inWhole*`、`plus`/`minus`/`compareTo`/`isNegative`/`absoluteValue`）、`TimeMark`（`markNow`/`elapsedNow`）、`measureTime`、
`Instant`（`systemNow`/`epochSeconds`/`nanosecondsOfSecond`）与 `sleep(Duration)`。不新增诊断码。
用户源码自定义访问器、`var` 扩展属性、block getter、`Duration` 运算符与 `Display` 不在本版。
Phase 1 覆盖顶层扩展属性解析与格式化，Phase 2 覆盖扩展属性准入、查找与标准源授权，Phase 4/5 覆盖扩展属性 getter lowering
与单调时钟/系统时钟/睡眠 runtime 入口。

## v0.97 启用边界

v0.97 继承 v0.96，在[网络 owner 与 `koven.net`](13-program-runtime-standard-library.md#网络-owner-与-kovennet)中公开每次调用的
超时：`TcpStream.connect`（companion）、`TcpListener.accept`、`TcpStream.read`／`write`／`writeAll`、`UdpSocket.receiveFrom`
与 `ConnectedUdpSocket.receive` 各加一个末位 `timeout: koven.time.Duration` 的同名重载，无时限接口不变。一次调用一个
单调时钟截止时间，不早于时限返回，中断、虚假就绪与 `writeAll` 的中间短写不重置；零或负时长立即超时、不调用宿主；
空数组规则先于时限；超时后 owner 照常可用，不取走连接、字节或报文，数组不变，`write` 有进度即 `Ok(n)`，`writeAll`
超时可能已交出前缀。`NetErrorKind` 追加 TimedOut，只表示调用方时限到期；宿主自行报告的超时仍为 Other。等待与时钟
（`poll`、`fcntl`、`clock_gettime`）仍只经 runtime 平台适配层，不开放用户 FFI。区间读写与 `connectHost` 的带时限
重载、`sendTo`／`send` 与主机名解析的超时、取消、socket 级默认超时、跨多次调用的截止时间对象、非阻塞与异步、
系统挂起期间的计时语义不在本版；只在部分分支 close 的 owner 仍按现行所有权规则处理，本版不放宽。不新增语法与
诊断码。Phase 2 覆盖标准源授权与成员重载，Phase 3 覆盖 socket 借用与数组的共享／独占借用，Phase 4/5 复用 NET3
运行时已有的带时限入口。

## v0.98 启用边界

v0.98 继承 v0.97，在[网络 owner 与 `koven.net`](13-program-runtime-standard-library.md#网络-owner-与-kovennet)中补齐其余
每次调用的超时：`TcpStream` 区间 `read`／`write`／`writeAll`、`TcpStream.connectHost`（companion）、`UdpSocket.sendTo`
（整数组与区间）与 `ConnectedUdpSocket.send`（整数组与区间）各加一个末位 `timeout: koven.time.Duration` 的同名重载，
无时限接口不变，时限规则同 v0.97。区间、目标端口 0、scope 与主机名等输入规则先于时限，空区间读写不等待；零或负时长
立即超时、不调用宿主，`connectHost` 也不解析。`connectHost` 的一个截止时间在解析之前取、覆盖整次调用，解析不可中途
打断，各次尝试按剩余地址平分剩余时间，最后一个地址得到全部剩余时间，某次尝试超时则继续下一个地址。UDP 发送超时
表示该报文没有发出，时长为正时空区间仍发出零长度数据报。不新增 `NetErrorKind` case、语法与诊断码。解析本身的时限、
Happy Eyeballs（并行尝试）、`SocketAddr.resolve` 的超时、取消、异步、socket 级默认超时与 Windows 不在本版。回环 UDP
发送不会阻塞，发送等待到期的路径只由运行时注入证明；`connectHost` 的多地址平分只经手动验证，CI 只覆盖单地址到期。
Phase 2 覆盖标准源授权、成员重载与两个隐藏原语，Phase 3 覆盖 socket 与数组的共享／独占借用，Phase 4/5 新增 UDP
带时限发送入口，区间读写与 `connectHost` 复用 NET3 运行时已有的带时限入口。

## v0.99 启用边界

v0.99 继承 v0.98，在[网络 owner 与 `koven.net`](13-program-runtime-standard-library.md#网络-owner-与-kovennet)中为主机名
解析加上时限：`SocketAddr.resolve`（companion）加一个末位 `timeout: koven.time.Duration` 的同名重载，带时限
`TcpStream.connectHost` 的解析改受整次调用的同一截止时间约束（之后的按地址平分同 v0.98），无时限接口不变，时限规则
同 v0.97。主机名规则先于时限；零或负时长立即超时、不解析。带时限解析在后台线程查询，到期返回 TimedOut（`endpoint`
为 null），时限内完成时结果与无时限 `resolve` 相同；被放弃的查询继续运行到宿主解析器自行放弃后自行释放，仍在运行的
被放弃查询达到 64 个时新的带时限解析返回 Other、不发起查询，这是软上限，并发调用可能短暂超出。不新增 `NetErrorKind`
case、语法与诊断码。取消正在进行的宿主查询、自建 DNS 客户端、Happy Eyeballs（并行尝试）、取消、异步、socket 级默认
超时与 Windows 不在本版。解析真实到期的端到端只在 Linux 以 `LD_PRELOAD` 让宿主查询变慢来验证，macOS 依靠对同一
代码路径的运行时注入。Phase 2 覆盖标准源授权、成员重载与一个隐藏原语，Phase 3 覆盖主机名的共享借用与地址数组的
独占借用，Phase 4/5 新增带时限解析的 runtime 入口（后台查询线程与完成通知）。

## v0.100 启用边界

v0.100 继承 v0.99，不新增语法、关键字与诊断码，只明确三处规则：`else` 之后紧跟 `->` 时属于外层 `when` 的 entry（Phase 1）；
扩展调用与扩展属性读取先按 receiver 类型筛选可见扩展，同名 local、参数、非扩展顶层声明不遮蔽，receiver 不匹配的扩展不构成
wildcard 歧义（Phase 2）；顺序容器与 `View` 的 MoveOnly 元素可作为比较、`String` 拼接与插值的操作数按共享借用读取
（Phase 3，Phase 4/5 只做借用读取，不复制元素）。`when` 主体、`in`、Elvis、`!!`、解构与 owned 初始化中的 MoveOnly 元素读取
不在本版，继续按既有规则拒绝。两个 exact import 的同名冲突规则不变。

## v0.101 启用边界

v0.101 继承 v0.100，在块与 lambda 体内新增[只读游标](10-ownership-borrowing-drop.md#只读游标) `borrow var`，不新增关键字、
诊断码与 ABI。Phase 1 只扩展 `local_borrow` 的 block element 产生式；Phase 2 按声明类型检查换绑来源，不接受复合赋值与非空到
可空的包装，窄化事实按 `var` 处理；Phase 3 要求初始化与换绑同根，并在游标存活期间冻结整个根；Phase 4/5 传递共享借用指针，
不复制节点也不改变析构次数。可写游标、`inout var`、多来源游标、游标存活期间改写不相交字段、`for` binding / `View<T>` / 函数值
作来源，以及闭包捕获不在本版。

本版另含五项小范围补充：`when` 分支条件支持[顺序容器包含性](06-blocks-control-flow.md#when-分支中的顺序容器包含性)；
`for` 循环绑定与解构绑定进入[稳定 place](06-blocks-control-flow.md#类型测试与流事实)清单；裸名 `Unit` 可作
[`Unit` 值](03-types-generics.md#unit-值)；新增 `firstOrNull` / `lastOrNull`；[错误模型](09-nullability-errors.md#错误模型)允许
以可预先判定的前置条件代替不 abort 的变体。均不新增关键字、诊断码与语法产生式。

## v0.102 启用边界

v0.102 继承 v0.101，仅新增 [`Char.isWhitespace()`](13-program-runtime-standard-library.md#文本字节与严格解析)
与[标准流字节写入](13-program-runtime-standard-library.md#无库缓冲的-stdout)。Phase 2 按既有可信标准源、
显式导入和成员查找规则定型。Phase 3 在写入调用期间共享借用字节数组。Phase 4/5 按原始字节写入对应
标准句柄并返回结果。语法、关键字、诊断码、用户扩展声明限制与 `trim` 空白集合不变。
本版不启用显式可关闭流、文件追加、定位写或持久化同步。

## v0.103 启用边界

v0.103 继承 v0.102，启用已有普通文件内的[定位写与文件、目录同步](13-program-runtime-standard-library.md#定位写与同步)。
Phase 2 按可信标准源与成员签名定型，Phase 3 核对调用期共享借用，Phase 4/5 按已验证的目标和参数
生成定位写及同步操作，返回既有 IO 结果。文件追加、显式流生命周期、文件锁与原子替换仍未启用。

## v0.104 启用边界

v0.104 继承 v0.103，不新增语法、关键字与诊断码，承载 E5 第三轮用户裁定的四项规则：
`View` 的 Copyable 元素下标与 `List` 一致（[Guide 12](12-collections-destructuring.md)，[SPEC-1336](../specs/active/1336-view-copyable-index.md)）；
`println` 正文与 LF 合并为一次写出且不加锁、并发 abort 各自完整报告（[Guide 09](09-nullability-errors.md#abort-输出合同)、[Guide 13](13-program-runtime-standard-library.md)，[SPEC-1337](../specs/active/1337-concurrent-output.md)）；
同包不同文件的顶层 `private` 声明可以同名，泛型 enum 的 `when` 值条件从 subject 取得类型实参（[Guide 02](02-names-files-packages.md)、[Guide 06](06-blocks-control-flow.md)，[SPEC-1338](../specs/active/1338-file-private-names-enum-when.md)）。
Phase 2–5 按各自 Spec 边界交付；`exitProcess` 是否等待在途 abort 报告、不可判等载荷的 `G.N ->` 及 MoveOnly 元素的 `view[i]` 取出不在本版。

## v0.105 启用边界

v0.105 继承 v0.104，不新增语法、关键字与诊断码，只在 `koven.math` 增加[任意精度数值](13-program-runtime-standard-library.md#任意精度数值-bigint-与-bigdecimal)
`BigInt`、`BigDecimal`、`RoundingMode` 与 `MathError`（[SPEC-1590](../archive/specs/1590-koven-math-big-numbers.md)）。
big 标准源只在用户源 wildcard 导入 `koven.math` 或精确导入四个名称之一时加入编译单元。Phase 2 按可信标准源、显式导入与成员签名定型，`BigInt`、`BigDecimal` 的构造只对实际加载的 big 标准源开放（L0143）；
Phase 3 按既有 Borrow 默认与 move-only value class 规则检查；Phase 4/5 把纯 Koven 实现按普通函数降低，不新增原语或 runtime。
运算符、科学计数法、有效数字上下文、浮点转换、128 位原生整数与可恢复的分配失败不在本版。

## v0.106 启用边界

v0.106 继承 v0.105，不新增语法、关键字与诊断码，只在 `koven.io` 增加[文件输出流](13-program-runtime-standard-library.md#文件输出流-filesink)
`File.sink` 与 `FileSink`（[SPEC-1593](../archive/specs/1593-file-sink.md)）。Phase 2 按可信标准源与成员签名定型，释放凭据 `FileHandle`
只在实际加载的 file 标准源内可命名，与网络凭据互不通用；Phase 3 按既有 move-only value class、`own` 接收者与共享借用规则检查；
Phase 4/5 把打开、写尽与关闭降低为文件 runtime helper，析构尽力关闭。读流、标准输入原始字节、元数据、目录创建、同句柄 sync、
定位、截断、改名与删除，以及库缓冲、跨线程转移不在本版。

## v0.107 启用边界

v0.107 继承 v0.106，不新增语法、关键字与诊断码，只在 `koven.io` 增加[文件读取流](13-program-runtime-standard-library.md#文件读取流-filesource-与标准输入原始字节)
`File.source` 与 `FileSource`、`stdin.readBytes`、三条标准流的 `info()` 与 `isTerminal()`、`StreamKind` 与 `StreamInfo`，并在 `koven.system` 增加只读
[`getenv`](13-program-runtime-standard-library.md#标准流信息与环境变量)（[SPEC-1594](../archive/specs/1594-file-source-and-host-info.md)）。Phase 2 按可信标准源与成员签名定型，读流复用 `FileHandle`
释放凭据，`getenv` 所在标准源只在用户源引用 `koven.system.getenv` 或通配导入 `koven.system` 时加入编译单元；Phase 3 按既有 move-only value class、`own` 接收者与共享借用规则检查；
Phase 4/5 把打开、单次分块读取、标准流元信息、终端判定与环境变量读取降低为文件 runtime helper，读流析构尽力关闭。元数据与目录创建、同句柄 sync、
定位、截断、改名与删除、修改环境、子进程，以及库缓冲、预读与跨线程转移不在本版。

## v0.108 启用边界

v0.108 继承 v0.107，不新增语法、关键字与诊断码，只在 `koven.io` 增加[文件元数据与目录创建](13-program-runtime-standard-library.md#文件元数据与目录创建)：`File.metadata`、`File.linkMetadata`、
`File.isSameFile`、`FileSource.metadata()`、`FileSink.metadata()`、`FileMetadata` 与 `Directory.create`、`Directory.createAll`（[SPEC-1595](../archive/specs/1595-io-s3-file-metadata-and-directories.md)）。Phase 2 按可信标准源与成员签名定型，
`koven.io` 不因修改时间依赖 `koven.time` 或 `koven.math`；Phase 3 按既有共享借用规则检查读写流的 `metadata()`；Phase 4/5 把 stat、lstat、fstat、mkdir 与逐级创建降低为文件 runtime helper，
修改时间在 128 位整数上换算后检查 Long 范围。权限位、所有者、访问与创建时间、新的 IoErrorKind case、失败回滚、同句柄 sync、定位、截断、改名与删除不在本版。

## v0.110 启用边界

v0.110 继承 v0.109，不新增语法、关键字、诊断码与 IoErrorKind case，只在 `koven.io` 增加[删除、改名与排他创建](13-program-runtime-standard-library.md#文件元数据与目录创建) `File.remove`、`File.rename`、`File.create`，
[同一句柄](13-program-runtime-standard-library.md#文件读取流-filesource-与标准输入原始字节)的 `FileSource.readAt` 与 `FileSink.sync`，`File.readLink`、`File.createSymbolicLink`、`FileId`、`FileMapping`、`Path.isAbsolute`／`parent`／`fileName`／`extension`，以及 `IoErrorReason` 的 NotSeekable、AlreadyExists、IsDirectory、NoSpace、ReadOnlyFilesystem、CrossDevice、DirectoryNotEmpty、BrokenPipe（[SPEC-1598](../archive/specs/1598-io-s4b-path-mutation-and-handle-io.md)）；目录创建遇到已存在对象的原因改为 AlreadyExists，读流打开目录的原因改为 IsDirectory，相应宿主失败的原因由 Unspecified 改为新 case。
Phase 2 按可信标准源定型；Phase 4/5 在文件 runtime 中加入 unlink、原子改名（Linux 经 syscall 调用 renameat2，macOS renamex_np，不支持时明确失败）、pread、fsync、排他打开与 symlink/readlink，并为上述 errno 分出独立内部码；FileMapping 由私有释放凭据持有描述符、以 pread 读取，不调用 mmap。
目录删除、递归删除、复制、跨文件系统移动、同句柄定位写、截断与 seek 不在本版。

## v0.109 启用边界

v0.109 继承 v0.108，不新增语法、关键字、诊断码与 IoErrorKind case，包含两项合并启用内容：

- **IO 错误原因与可等待标准输入**（[SPEC-1597](../archive/specs/1597-io-s4a-error-reasons-and-awaitable-stdin.md)）：在 `koven.io` 增加[错误原因](13-program-runtime-standard-library.md#同步-io-与资源责任) `IoErrorReason`、`IoError` 的第五个公开字段 `reason` 与[非阻塞标准输入的等待读取](13-program-runtime-standard-library.md#文件读取流-filesource-与标准输入原始字节) `stdin.awaitBytes`。`IoError` 的普通构造器由 4 参改为 5 参，既有分类、穷尽 `when`、错误优先顺序与 `toString()` 不变。Phase 2 按可信标准源定型；Phase 4/5 在文件与标准流 runtime 中为 ENOTDIR、ELOOP、ENAMETOOLONG、EAGAIN／EWOULDBLOCK、EBADF 分出独立内部码，并把标准输入的可读等待降低为一次 poll。FileSource 的等待读取、等待超时与取消、readLine 的等待版本、公开 errno 或描述符、删除、改名、排他创建与同句柄定位、sync、截断不在本版。
- **进程调用名与工作目录**（[SPEC-1600](../archive/specs/1600-process-invocation-name-and-current-directory.md)）：在 `koven.system` 增加[进程调用名与工作目录](13-program-runtime-standard-library.md#进程调用名与工作目录)：`invocationName` 与 `currentDirectory`；`main(args)` 仍不含 argv[0]，入口前的 UTF-8 预检与 operational failure 不变。Phase 2 按可信标准源定型，两者与 `getenv` 同源按需加载并带上 `koven.io`；Phase 4/5 把查询降低为文件 runtime helper，只有调用 `invocationName` 的程序由 native wrapper 记录宿主 argc／argv，工作目录以增长缓冲调用 getcwd。可执行文件路径、修改工作目录或环境、pid 等其他进程信息、子进程与终端模式不在本版。

## v0.111 启用边界

v0.111 继承 v0.110，不新增语法、关键字、诊断码与 IoErrorKind case，补录已随标准库并入的两项系统能力并修正其资源与恢复缺口（[SPEC-1601](../archive/specs/1601-process-and-terminal-contract.md)）：

- **子进程**：在 `koven.system` 增加[子进程](13-program-runtime-standard-library.md#子进程-process) `Process.status`、`output`、`statusWith`、`outputWith` 与 `ExitStatus`、`ProcessOutput`。Phase 2 按可信标准源定型，与 `getenv` 同源按需加载；Phase 4/5 以 posix_spawnp 启动、poll 同时排空两条捕获管道，管道两端带 close-on-exec（macOS 建管道与启动子进程互斥）。向子进程写入标准输入、流式句柄、超时、终止与进程组不在本版。
- **终端尺寸与原始模式**：在 `koven.io` 增加 `TerminalSize`、三条标准流的 `terminalSize()` 与[作用域原始模式](13-program-runtime-standard-library.md#标准流信息与环境变量) `stdin.withRawMode`。Phase 4/5 以 TIOCGWINSZ 与 tcgetattr／cfmakeraw／tcsetattr 实现；runtime 以进程级锁、计数与静态保存区管理作用域，`exitProcess` 与 abort 报告前在同一把锁内置一次性终止标志并写回，此后不再切换终端。外部信号时的恢复、带超时读取、尺寸变化通知与逐项终端标志不在本版。
