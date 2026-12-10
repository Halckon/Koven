# Inout 目标的消费式原地更新：`update` 原语候选设计

> **性质**：非规范候选设计 · **状态**：未启用，待评审 · **读取时机**：仅在评审 Inout 移出规则、原地所有权原语或标准库 `replace` / `swap` 的扩展时 · **唯一真源**：现行语义仍以 [Guide](../guide/README.md) 为准

本文提出在保留“Inout 不可直接移出”（[Guide 10](../guide/10-ownership-borrowing-drop.md)，L0133）的前提下，增加一个编译器绑定的标准所有权原语，补上“取出旧值、加工后写回”这一现有原语表达不了的写法。本文不启用任何能力；启用需要新的 Guide 版本与 Spec。

## 1. 问题

`Inout T` 形参与 `&` 再借用是已初始化 place 的独占、非 owning 绑定：可以读取、再借用和整值替换，不允许把 `MoveOnly` 值移出后留下未初始化的 place（L0133）。现有的两个原语保证置换过程中 place 始终完整：

```kotlin
fun <T> replace(inout place: T, own new: T): T
fun <T> swap(inout a: T, inout b: T): Unit
```

它们覆盖“新值事先已知”的情形。新值依赖旧值时，现行规则下只能先放一个占位值：

```kotlin
val old = replace(&state, 占位值)
state = old.advance(event)
```

`T` 没有廉价、合法的占位值时（非空、无默认值的状态机、树节点、带析构的资源），这种写法无法成立。常见的绕法是把字段改成 `T?`，再用 `replace(&p, null)!!`，代价是可空性污染类型、增加一次永不失败的运行时检查。下列写法目前都报 L0133：

```kotlin
state = state.advance(event)            // advance 是 own 方法
node.left = rotate(node.left)           // 树重组
builder = builder.with(x)               // 按值风格的 builder
p = Wrapper(p)                          // 包装原值
```

普通借用结果（`borrow U from x`）只交付只读 shared loan，Inout 来源也不能交付 inout 返回，它不转移所有权，与这个缺口无关。

## 2. 定位：基底、库还是语法

按“基底能力 / 语法糖 / 库”划分：

- **基底能力**：一个编译器绑定的原语。它在安全代码中无法用现有能力组合出来（取出旧值本身就是 L0133），因此必须由编译器提供，与 `replace`、`swap` 同类。
- **库**：返回 `Unit` 的便捷形式是基底在 `R = Unit` 时的特化，语义上不需要第二个原语。若现行语法能写出 `Unit` 值（Guide 03 只规定 Unit 可用于兼容的值上下文与 lambda 尾值），它就是一行库函数 `updateWith(&place) { old -> Pair(transform(old), <Unit 值>) }`；否则作为同一原语的第二个入口由编译器绑定，共用第 4 节的合同。
- **语法**：不引入。不对 `p = f(p)` 做语法特判，不引入 Swift 式“先消费、出口前重新初始化”的一般机制。

`Inout` 的基本规则与 L0133 不变。

## 3. 候选 API

```kotlin
// 基底：编译器绑定，与 replace / swap 同属标准所有权原语
fun <T, R> updateWith(inout place: T, transform: (own T) -> Pair<T, R>): R

// 便捷形式：基底在 R = Unit 时的特化
fun <T> update(inout place: T, transform: (own T) -> T): Unit
```

用法：

```kotlin
update(&state) { old -> old.advance(event) }
update(&node.left) { old -> rotate(old) }
val response = updateWith(&state) { old -> old.process(event) }   // process 返回 Pair<State, Response>
```

说明：

- 参数模式按 Koven 现行写法（`inout place: T`），函数类型的参数契约写在类型里（`(own T) -> ...`）；lambda 参数不重复书写模式，由期望函数类型提供（[Guide 07](../guide/07-calls-lambdas-closures.md)）。
- 双结果用[标准 Pair](../guide/02-names-files-packages.md#标准-pair)，Koven 没有元组类型。
- 命名参照 Kotlin：`MutableStateFlow.update { old -> new }` 与本原语形状相同。Kotlin 的 `Flow.transform` 含义不同，不宜借用；`updateAndGet` / `getAndUpdate` 返回新值或旧值，与“附带结果”不同。带结果的名字 `updateWith` 是占位，待命名评审。
- 不需要 `T` 满足 `Copyable`、提供默认值或可空。

## 4. 语义合同

调用 `updateWith(&place, transform)`：

1. 按源码顺序求值实参：先对 `place` 建立 exclusive loan，再求值 `transform`。
2. 原语把 `place` 中的旧值作为 owned 值交给 `transform`，**恰好调用一次**。
3. `transform` 正常返回后，原语把 `first` 写回 `place`，再以 owned 值返回 `second`，最后结束 exclusive loan。
4. 旧值的所有权已交给 `transform` 的 own 参数，原语不再析构它；写回的新值由 `place` 原有的 owner 负责。

`place` 在第 2 步到第 3 步之间暂时没有值。这段空洞不可被观察到，理由逐条对应现行规则：

| 可能观察空洞的途径 | 为什么不可能 | 依据 |
|---|---|---|
| `transform` 读写 `place` 或与之重叠的 place | `transform` 求值时 `place` 已处于 exclusive loan 之下；闭包捕获 `place`、其前缀或字段建立 shared capture，与之冲突（L0135） | Guide 07 捕获规则，Guide 10 冲突矩阵 |
| `transform` 不返回新值就离开 | lambda 体中的 `return` 只退出最近的 lambda；正常完成路径必须交付 `Pair<T, R>`，由类型检查保证 | Guide 06、07 |
| `transform` 中途失败，调用方恢复执行 | Koven 没有可恢复异常；不可恢复错误终止进程（Abort），不展开栈，任何代码都看不到空洞 | Guide 04 |
| `transform` 逃逸、被保存或多次调用 | 原语同步调用一次、不保存；`transform` 是普通 Borrow 函数参数，借用闭包本就不能逃逸（L0137） | Guide 07 |
| 挂起或取消 | 现行版本没有挂起；协程属于 v3，不在现行版本 | Guide 15 |

所以原评审稿中的“必须重新初始化”“不得重复析构”“禁止重叠访问”“不可逃逸”等合同，大部分已由现行规则或类型系统保证，不需要新的数据流分析。真正新增的只有原语自身：编译器识别受信任标准源的这一声明，按上表固定求值次序，并保证 lowering 中恰好调用一次、写回前不析构。

## 5. 对编译器与离线内核的影响

- **前端**：在 `OwnershipPrimitiveKind` 增加一类，由受信任标准源授权，方式同 `replace` / `swap`。调用点的所有权检查与普通调用相同：一个 Inout 实参加一个 Borrow 函数实参，捕获冲突沿用现有规则；L0133 的豁免只属于原语内部，与 `replace` 的豁免同理。
- **离线所有权内核**：调用方一侧就是 Inout 实参加闭包实参的调用，现有 `CallUnit` 的独占借用与冲突判定已足够；闭包体是一个以 own 参数开始、返回值交付新值的普通函数体，不需要“转换区域”或新的内核操作。
- **codegen**：原语展开为读出旧值、调用、写回、交付结果；`Pair` 的打包与拆包由后续优化消除，不进入语言合同。

## 6. 已知限制与未决问题

1. **闭包不能消费捕获的移动专属值。** Koven 没有“只调用一次”的函数类型：借用闭包不能按值移出捕获，move 闭包可多次调用，同样不能安全消费捕获。因此 `old.advance(event)` 要求 `event` 是 `Copyable`，或 `advance` 只借用它。若需要消费捕获，属于另一项基底能力（一次性函数类型），不在本提案内。
2. **依赖“没有可恢复失败”。** 第 4 节的论证依赖 Abort 不展开栈、没有挂起与取消。将来若引入可恢复 panic、可取消挂起或协程中的 `transform`，必须重新审视本原语，届时可能需要禁止 `transform` 挂起，或在失败路径上写回占位值。
3. **只支持单个目标。** 多目标的同时更新可以组合 `swap` 或嵌套调用，暂不提供。
4. **命名待定**：`update` / `updateWith`，以及是否只提供带结果的一个原语、由库提供 `update`。

## 7. 对原评审稿的意见

原稿的方向（保留 L0133、不引入 Swift 式重新初始化、不做 `p = f(p)` 语法特判、补一个通用原语）合理，本文沿用。以下几处做了修改：

- **一个基底原语加一个库函数**：原稿主张两者共享一个模型，本文进一步只让带结果的形式成为编译器原语，`Unit` 形式由库定义。
- **签名改为 Koven 写法**：用 `inout place: T` 与 `(own T) -> ...`，用 `Pair` 代替不存在的元组，去掉 `intrinsic` 关键字（编译器绑定通过受信任标准源授权表达）。
- **合同大多由现有规则保证**：原稿让所有权内核验证“移出与重新初始化”，并引入转换区域；实际上空洞只存在于原语内部，调用方的检查就是普通的 Inout 加闭包调用（第 4、5 节）。
- **“只调用一次”不能让用户依赖**：原稿的 Call Once 合同成立，但 Koven 闭包体仍不能消费捕获，原稿的状态机示例隐含了这一点（第 6 节第 1 条）。
- **命名向 Kotlin 靠拢**：`transform` 在 Kotlin 中已有他义，改用 `update`。
- **实现分层表不进入设计合同**：lowering 与优化细节属于后续 Spec。

## 8. 启用路径（非本文授权）

1. 评审命名与“一个原语还是两个”。
2. 形成新的 Guide 版本：Guide 10 原语一节与 Guide 13 标准原语一节增加条目，写明第 4 节合同与诊断。
3. Spec：前端原语身份与授权、所有权检查用例（L0135 捕获冲突、L0137、L0133 不受影响）、codegen 展开、conformance 程序。
4. 离线内核测试宿主：调用点投影为 Inout 实参加闭包实参，与前端逐例对照。

验收至少包括：状态机消费式转换、树节点旋转、带析构的资源的转换（析构次数恰好正确）、闭包捕获 `place` 或其前缀报 L0135、闭包逃逸报 L0137、`transform` 内 Abort 不产生可观察状态，以及 `replace` / `swap` 行为不变。
