# Koven v0.107：空安全与错误值

> **性质**：规范性语言规范 · **状态**：current（v0.107） · **读取时机**：实现或评审 nullable、Nothing、Result、error 与 postfix ? 时 · **唯一真源**：本页

本页是现行 Koven v0.107 规范的一部分。规则正文优先于示例；未在本页定义的相邻概念通过链接转交给对应领域页面。

## 错误模型

Koven 不提供异常、`throw`、`try`、`catch` 或栈展开。失败分三类：合法的“没有值”用 `T?`；
可预期、可恢复的失败用 `Result<T, E>`；程序不变量被破坏用 abort。标准库中任何可能因调用者
提供的输入而 abort 的 API，都必须让调用者能够避免 abort：提供返回 `T?` 或 `Result` 的版本，
或者其前置条件可由调用者用公开的只读操作预先判定（如先查 `size`、比较下标或参数符号），且该
前置条件写在 API 的契约中（v0.101）。成功与否只有执行后才能知道的 API（解析、转换、溢出运算、IO）
必须提供前一种版本。已有变体见
[checked 运算变体](04-expressions-operators.md#checked-运算变体)、
[转换的 OrNull 族](04-expressions-operators.md#整数-range-与显式整数转换)与
[`getOrNull`、`firstOrNull` 与 `lastOrNull`](12-collections-destructuring.md#索引是-place不是隐式-owned-返回)。

## `error()` 与空安全运算符

Koven 使用标准函数 `error()` 表示不可恢复终止：

```kotlin
fun divide(a: Int, b: Int): Int {
    if (b == 0) error("division by zero")
    return a / b
}
```

- `error` **不是关键字**，而是标准库顶层函数：`fun error(message: String): Nothing`。`Nothing`
  的 bottom-type 规则适用于所有返回 `Nothing` 的 callable，不按函数名特判。
- `error()` 不抛出可捕获异常，而是终止进程（abort）。
- `Nothing` 参与 bottom-type 类型推导：`if` 一个分支返回 `Nothing`，另一分支返回 `T`，整体类型推导为 `T`。`Nothing` 在普通局部 `val`/`var` 初始化式中的终止传播见[控制流 `return` 边界](06-blocks-control-flow.md#return-边界)；局部解构 `val (a, b) = <Nothing>` 由 Phase 2 以 `L0172` 拒绝（见[局部结构化解构](11-copyability-layout-construction.md#局部结构化解构)）。

**非空断言 `!!` 保留**，定义为纯语法糖，不引入新的运行时机制：

```kotlin
import koven.text.byteLength

fun nameBytes(own name: String?): Int = name!!.byteLength()
```

`e!!` 精确求值一次，类型从 `T?` 收窄为 `T`；失败效果等价于标准 abort。
assertion 的 Abort 身份由编译器绑定，不受同名 `error` 遮蔽；显式 `error(...)` 保持普通名称解析。

## Abort 输出合同

abort 时，runtime 先把已由 `println` 交付但尚未写出的标准输出全部写出，再向 stderr 写两行：

```text
abort: <message>
  at <logical-path>:<line>:<column>
```

- `<logical-path>` 是 source root 内的逻辑路径，与诊断使用的路径相同；行、列从 1 开始，列按
  Unicode 标量计数，指向触发 abort 的表达式起点。
- 每份报告整体写出，不与其他线程的报告交错。多个线程同时 abort 时，进程终止前已经开始报告的线程都写完各自的报告，
  先后顺序不作规定；尚未触发 abort 的线程不会被等待。
- `error(message)` 原样输出 `message` 的 UTF-8 字节，不转义、不追加内容。编译器触发的 abort
  使用固定文本：

  | 来源 | message |
  |---|---|
  | `!!` | `null assertion failed` |
  | 索引越界 | `index <i> out of bounds for size <n>` |
  | 整数溢出 | `integer overflow in <op>`，`<op>` 为 `+`、`-`、`*`、`/`、`%` 之一 |
  | 除以零（`/` 与 `%`） | `division by zero` |
  | checked 转换失败 | `value out of range for <Target>` |
  | `Map.requireValue` 缺键 | `missing key` |
  | 空列表上 `removeFirst`/`removeLast` | `list is empty` |
  | 区间视图端点越界或反向 | `range out of bounds` |
  | 以负数长度构造容器 | `negative size` |
  | 线程创建失败 | `thread creation failed` |
  | 内存分配失败或分配大小超限 | `allocation failed` |
  | 长度换算超出目标 `size_t` | `size overflow` |
  | 共享所有权引用计数溢出 | `reference count overflow` |
  | `println` 写标准输出失败 | `stdout write failed` |

  编译器内部不变量被破坏时 message 以 `internal error: ` 开头，后接简短描述；这类 abort 对合法
  程序不应出现。

- 写 stderr 失败时忽略，不重试。写完后进程以 SIGABRT 终止，不执行尚未运行的 drop。
- 任何线程中的 abort 都终止整个进程，不转成 `Err`，不展开其他线程的栈。

## `Result<T, E>` 与 Postfix `?`

v1 把可预期、可恢复的失败表达为普通返回值，不提供异常体系。源语言精确没有 `throw`、
`try`、`catch`、`finally`、`throws`、可捕获异常类层级或异常栈展开；函数返回类型
`Result<T, E>` 本身就是完整失败契约，不再用第二个关键字重复声明。合法但没有值使用 `T?`，
可恢复失败使用 `Result<T, E>`，程序不变量破坏使用不可捕获的 `error()` abort，三者不得
混用。

```kotlin
fun readConfig(path: String): Result<Config, IoError> {
    val text = File.readText(path)?    // Err 分支在此提前返回
    val parsed = parse(text)?
    return Ok(parsed)
}
```

- `expr?` 只传播 `Result`。它所在最近 callable 的返回类型必须是 `Result<T, E>`，operand
  类型必须是 `Result<U, E>`，其中 `E` 精确相同。v1 不把 `?` 开放为用户可实现协议，不传播
  `T?`，也不做 `Into`/`From` 式隐式错误转换；错误类型变化必须由显式 `when` 或后续标准库
  `mapError` 完成。
- `expr` 只求值一次。`Ok` 分支把 `success` 交付为 `expr?` 的值，按 `Copyable` 规则复制或移出，
  并继续当前 callable。该交付沿用[结构移动规则](11-copyability-layout-construction.md)。
- `Err` 分支从最近 callable 普通提前返回。若 `U` 与 `T` 相同，交付整个原 `Result<T, E>`。
  若 `U` 与 `T` 不同，从原 `Result<U, E>` 的活动 `Err` 取得原错误值 `E`，构成并交付目标
  `Result<T, E>` 的 `Err`。Copyable 错误按值交付，MoveOnly 错误转移原所有权。该过程沿用原
  `E` 的类型和值，省去错误转换或克隆。函数内的 `?` 退出该函数，lambda 内的 `?` 退出该 lambda。
- `?` 的优先级与 `!!` 相同，归入[表达式与运算符规则](04-expressions-operators.md)运算符层级表的第 1 级（postfix，左结合，
  可连续）。由于 `?.` 是 Kotlin safe-member 的单一最长匹配 token，传播后立即访问普通成员
  必须显式分组为 `(foo()?).bar`；`foo()?.bar` 永远表示 safe member（现行版本 `?.` 语义暂未启用，详见[Nullable 的阶段交接](15-conformance-and-staging.md#nullable-的阶段交接)），不解释为 `foo()?` 后
  接 `.bar`。
- `?` 与 `!!` 的差异：`!!` 面向 `T?`，失败时 `error()`（abort，不可恢复）；`?` 面向
  `Result<T, E>`，失败时是**callable 级别的普通提前返回**，把错误值交还给调用者，不终止进程。
  二者不能混用（不能对 `Result<T, E>` 用 `!!`，也不能对 `T?` 用 `?`）。
- 与[所有权规则](10-ownership-borrowing-drop.md)的交互：当活动载荷为 MoveOnly 时，取值消费
  原载体并交付该载荷。异载体的 `Err` 路径先形成目标返回值，再按普通 return 规则清理局部值。
  已交付的错误 owner 由调用者接收。

Parser 只建立 postfix AST，不拥有 callable 返回类型或 `Result` 名称绑定信息，因此在所有
expression context 接受 `?`；上述 callable、operand 与 `E` 约束由类型检查形成诊断。所有权
检查把 `Err` 传播视为普通 return 路径，lowering 在该路径生成正常 drop，
不得引入 unwind cleanup。应用边界使用 `when` 选择恢复、转换、报告或调用 `error()`；
`Result` 不“接住异常”，因为该模型中没有异常被抛出。

`Result<T, E>`、`Ok` 与 `Err` 属于[内建环境](02-names-files-packages.md#标准环境与允许加载的标准库源)，
单文件与 project 相同，不需要 import。

### `Result` 必须被使用

类型为 `Result<T, E>` 的表达式出现在结果被丢弃的位置时，Phase 2 报 `L0171`（不正常完成即 `Nothing` 发散的表达式不触发该诊断）。丢弃的位置包括普通 block 中的全部表达式语句、control/lambda body 中的非尾部表达式，以及结果类型为 `Unit` 的 lambda 中的尾表达式。作为 `?` 的
operand、作为 `when` 的 subject、绑定到 `val`/`var`、作为实参或返回值、赋值给字段都算使用。
诊断的 help 给出三种处理方式：用 `?` 传播、用 `when` 处理，或绑定到局部 `val` 以表示有意忽略。
本规则只针对 `Result`；其他类型的返回值被丢弃不报诊断。

## Nullable flow 与 extraction

### 共同求值、证明与 owner 原则

- nullable subject/operand 精确求值一次。null 判别只读取 nullable source，不复制、retain、移动
  或改变 wrapper；成功的 non-null edge 产生绑定到同一 root/place/loan identity 的 non-owning
  proof/view。Borrow/Inout binding、普通字段和容器元素可形成只读 proof，但不因此获得 owned
  inner 或可移动 root。field/element proof 仅绑定一次求值的内部 subject；
  后续重新求值同一字段或元素表达式不因此自动 smart cast。
- proof 只证明同一 source 在当前 CFG edge 非空，不产生第二个 `T` owner。shared read、projection
  或显式 `Rc.share()` 可复用该 view；owner/place move/drop、赋值、冲突调用及 branch join 继续
  按[控制流](06-blocks-control-flow.md)与[所有权规则](10-ownership-borrowing-drop.md) 终止 proof。ADR-0017 首版 SSA 只表示 owned nullable Value 的 branch；loan/place
  subject 的 native proof 需要后继 nullable-place branch ADR，不能把 loan 伪装成 owner。
- 从已证明非空的 `T?` 取得普通 Value `T` 时统一采用 extraction：`T : Copyable` 复制 inner，
  原 nullable root 仍可用；MoveOnly `T` 消费**整个** nullable root 或 temporary，并把唯一 inner
  obligation 转交给结果。不得从 Borrow/Inout binding、普通字段、容器元素或其他不能整体
  Value-deliver 的 place 移出 inner 后留下 wrapper/owner 洞。
- MoveOnly extraction 只能在已有 non-null proof 的 edge 执行 take，消费 wrapper 并转移 inner；
  nullable `when` 直接使用 branch proof，`!!` 则先自行建立 null/non-null branch。`!!` 的 null
  edge不执行 take，而是直接进入 compiler-bound Abort，因此没有正常后继，也不生成 unwind
  cleanup。只有成功 take 的 non-null edge继续执行，原 binding 在该 edge 已 moved，后续使用
  沿用 L0131。

### nullable `when` 的剩余域

- subject 仍按[控制流规则](06-blocks-control-flow.md) 只求值一次。对稳定 `T?` subject，显式 `null` condition 的匹配 edge
  获得 null fact，不匹配 edge 获得 non-null fact；后续 entry 接收之前所有未匹配 condition 的
  剩余域，最终 `else` 接收完整补集。
- 同一 entry 的逗号 alternatives 独立从该 entry 的输入域判断，body 只保留所有可到达匹配
  alternative 共同成立的事实。因此 `null, SomeCase -> ...` 不把 body 错误收窄为非空；只有
  每条可达 alternative 都证明非空时，body 才获得 `T` view。
- nullable enum/Boolean 的 case coverage 与 null coverage 组合现行有限域规则；重复覆盖、非穷尽、
  branch type 与非法 condition 继续使用 L0108–L0112。临时 subject 没有可供源码复用的 stable
  binding，但 lowering 仍必须在内部携带同一 subject owner，不能重新求值表达式。
- 分支内只读/借用 subject 使用 non-owning view；若表达式上下文要求 Value `T`，则按[共同求值、证明与 owner 原则](#共同求值证明与-owner-原则)
  Copy/Consume extraction。未提取 temporary 按完整表达式边界析构；named owner 始终服从现行 ASAP/liveness，
  合流后仍有合法使用时不得在分支出口提前析构。已提取分支不再为原 subject drop wrapper
  或 inner；转移后的结果 owner 保留正常析构义务。

### 非空断言 `!!`

- `e!!` 具有本页[错误与空安全表面](#error-与空安全运算符)定义的表面语义：要求 `e : T?`、结果为 `T`，失败等价于
  `error("null assertion failed")`（见[Abort 输出合同](#abort-输出合同)）；此等价仅描述失败效果，assertion 使用 compiler-bound Abort，
  不执行 `error` 名称查找，也不受同名声明遮蔽；显式 `error(...)` 仍遵循普通名称解析。
- `e` 为 `Copyable` nullable 时，非空 edge 复制 inner；若 `e` 是可继续访问的 place，原值保持
  可用。`e` 为 MoveOnly nullable 时，`!!` 是 Value extraction，必须整体消费合法 owner
  root/temporary。Borrow/Inout binding extraction 使用 L0133，普通字段 partial extraction 使用
  L0132，顺序容器 element extraction 使用 L0136，active-loan 冲突使用 L0135；这些拒绝不适用于
  Copyable inner 的普通复制。
- `!!` 不提供 place-preserving borrow unwrap，也不根据外层 Borrow receiver/call argument
  静默改变结果契约。需要非消费访问时使用显式 null check/nullable `when` 的 non-null view；
  borrow-return 或可存储 nullable view 等待后续语言设计。
- 非 nullable operand 继续使用 L0085；move/partial-move/loan 失败使用上述
  L0131–L0133/L0135/L0136 稳定分类，不把 L0134 的 mutable-place 含义挪作 extraction。
  本规范不分配 L0153，也不把 codegen 尚未接线伪装成新的源码错误。

### Elvis 运算符 `?:`

- **求值与短路**：`left ?: right` 先求值 `left` 一次。若运行时非空，直接产生其内层非空值且**不求值** `right`；若为空，再求值 `right` 并以其结果作为整体结果。
- **类型规则**：`left` 必须具有可空类型 `T?` 或 `Nothing?`，否则报 `L0085`。
  - 当 `left` 为 `Nothing?`（例如 `null`）时，左侧永远无法绕过右侧，`right` 继承外层 expected type（若有）并决定整体类型；
  - 当 `left` 为非 `Nothing` 的 `T?` 时，以非空 `T` 作为 `right` 的 expected type 检查 `right`（兼容 `T` 或发散 `Nothing`，不兼容报 `L0084`），整体结果为 `T`。
- **流事实**：若 `left` 是稳定可追踪 place 且 `right` 发散不正常完成（例如 `val x = opt ?: return` 或 `opt ?: error("missing")`），Elvis 之后的正常后继路径保留 `left : T` 的非空证明事实。
- **所有权与 extraction**：与 `!!` 和 nullable `when` 共享本节[共同求值、证明与 owner 原则](#共同求值证明与-owner-原则)。`T : Copyable` 时非空分支复制 inner，原可空 binding 仍可用；`T` 为 `MoveOnly` 时非空分支执行整体 Value extraction（消费合法 owned root 或 temporary），不得对 Borrow/Inout binding、普通字段或容器元素执行部分移动（沿用 `L0131`–`L0133`、`L0135`、`L0136`）。Phase 4 现行切片覆盖范围见[Nullable 的阶段交接](15-conformance-and-staging.md#nullable-的阶段交接)。

### 安全调用 `?.`

- `r?.m` 的 receiver 为 `r : T?` 或 `r : T`。`r` 精确求值一次；为 null 时整个表达式结果为 null，
  否则结果等同 `r.m` 作用于非空 inner。结果类型为 `M?`；成员类型 `M` 本身已可空时结果仍为 `M`，
  不叠加。receiver 类型不可空时与 Kotlin 一致地准入：不会短路，结果类型仍为 `M?`；本版不定义
  “不必要的安全调用”警告。
- 每个 `?.` 只短路自身这一环：`a?.b.c` 中 `.c` 作用于 `a?.b` 的可空结果，按普通成员访问规则
  拒绝；需要逐环短路时写 `a?.b?.c`。
- 具名 receiver 按普通 `.` 的规则只被借用，表达式之后仍可用；临时 receiver 在表达式结束时 drop。
- 结果只能是 `Copyable` 值（如 `u?.age`），或方法返回的新 owned 值（如 `u?.greet()`）。读取
  MoveOnly 字段（如 `String` 字段 `u?.name`）会形成条件借用结果，本版不定义，Phase 2 以 L0175
  拒绝（primary 为该表达式）；需要时先显式判空，再在非空 view 上读取。
- 需要 `inout` 或可变 receiver 的方法不能经 `?.` 调用。
- 对于内建非 nominal 类型，v1 已支持以下只读安全成员（同样接纳非空 receiver 并返回可空结果，具名绑定按 Borrow 读取）：
  - `String?.length: Int?`：UTF-8 字节数（与 `koven.text.byteLength()` 一致，无 UTF-16 层）；
  - `String?.isEmpty(): Boolean?`：等价于字节长度为 `0`；
  - `IntRange?.size: Int?`、`LongRange?.size: Long?`：空区间返回 `0`，非空区间按端点位宽受检计算 `last - first + 1`（溢出时触发 abort `integer overflow in range size`）；
  - 上述三组在非空 receiver 上也可用普通 `.` 读取，结果不带可空：`String.length: Int`、`String.isEmpty(): Boolean`、
    `IntRange.size: Int`、`LongRange.size: Long`，含义相同，见[内建只读成员](05-declarations-callables.md#内建只读成员)；
  - `Array<T>?.size` / `List<T>?.size` / `MutableList<T>?.size` / `Map<K, V>?.size` / `MutableMap<K, V>?.size`：均为 `Int?`。

| 代码 | 含义 | 定位 |
|---|---|---|
| L0175 | 安全成员访问读取 MoveOnly 字段 | primary 为 `?.` 表达式 |
