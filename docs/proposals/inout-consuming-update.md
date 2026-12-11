# Inout 目标的消费式原地更新：`update` 原语候选设计

> **性质**：非规范候选设计 · **状态**：候选提案，未启用，不进入 v1 · **读取时机**：仅在评审 Inout 移出规则、原地所有权原语或标准库 `replace` / `swap` 的扩展时 · **唯一真源**：现行语义仍以 [Guide](../guide/README.md) 为准

本文提出在保留“Inout 不可直接移出”（[Guide 10](../guide/10-ownership-borrowing-drop.md)，L0133）的前提下，增加一个编译器绑定的标准所有权原语，补上“取出旧值、加工后写回”这一现有原语表达不了的写法。本文不启用任何能力，不修改 Guide，也不放宽 L0133：普通 inout 仍不能移出。启用需要新的 Guide 版本与 Spec。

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
- **库**：返回 `Unit` 的便捷形式是基底在 `R = Unit` 时的特化，语义上不需要第二个原语；两个入口底层只做一套 lowering。`update` 能否写成纯库封装（`updateWith<T, Unit>(&place) { old -> Pair(transform(old), Unit 值) }`），要先验证两件事再定：`Pair<T, Unit>` 的原生 ABI，以及把拥有式回调 `transform` 转发进内层 lambda 的所有权（见第 6 节）。验证不成立时，`update` 作为同一原语的第二个入口由编译器绑定，共用第 4 节的合同。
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
val response = updateWith<State, Response>(&state) { old -> old.process(event) }   // process 返回 Pair<State, Response>
```

说明：

- **类型实参**：`update` 的 `T` 由 inout 实参确定。`updateWith` 的示例写出完整的 `<State, Response>`：现行规则不从带参 lambda 的函数体推导类型实参，也不从结果上下文推导，`Response` 无从得出。本提案不依赖任何新的推导规则；放宽推导属于另一项独立提案。

- 参数模式按 Koven 现行写法（`inout place: T`），函数类型的参数契约写在类型里（`(own T) -> ...`）；lambda 参数不重复书写模式，由期望函数类型提供（[Guide 07](../guide/07-calls-lambdas-closures.md)）。
- 双结果用[标准 Pair](../guide/02-names-files-packages.md#标准-pair)，Koven 没有元组类型。
- 命名参照 Kotlin：`MutableStateFlow.update { old -> new }` 与本原语形状相同。Kotlin 的 `Flow.transform` 含义不同，不宜借用；`updateAndGet` / `getAndUpdate` 返回新值或旧值，与“附带结果”不同。带结果的名字 `updateWith` 是占位，待命名评审。
- 不需要 `T` 满足 `Copyable`、提供默认值或可空。

## 4. 语义合同

调用 `updateWith<T, R>(&place, transform)`（位置实参或具名实参均可）：

1. **实参求值**：全部实参按源码中的书写顺序各求值恰好一次，具名实参也不例外（例如 `updateWith(transform = f, place = &s)` 先求值 `f`）。每个实参求值完毕，立即应用其参数模式：`place` 此刻建立 exclusive loan，其目标地址只计算这一次；`transform` 此刻成为 Borrow 函数实参，它的捕获 loan（shared，或 mutating closure 的独占借用）此刻已经活跃，并持续到调用结束。两种书写顺序因此对应两种不同的冲突方向：
   - **`place` 在前**（位置实参的常规写法）：求值 `transform` 时，`place` 的 exclusive loan 已建立；`transform` 捕获 `place`、其前缀或字段所建立的 capture loan 与之冲突，报 L0135。
   - **`transform` 在前**（具名实参把 `transform` 写在前面）：求值 `transform` 时 `place` 的 exclusive loan **尚未**建立；捕获 loan 先成立并保持活跃，随后对 `place` 建立 exclusive loan 时与这个活跃捕获冲突，同样报 L0135。
   两种顺序下被拒绝的是同一类程序：`transform` 与 `place` 存在重叠访问。冲突检测的发生点不同，primary 是后发生的那一个 loan，但结论一致。
2. **取出旧值**：全部实参就绪后，原语才从该地址取出旧值，作为 owned 值交给 `transform`。
3. **回调**：`transform` 被同步调用**恰好一次**，原语不保存它，调用结束后也不再引用它。
4. **写回与交付**：`transform` 正常返回 `Pair<T, R>` 后，原语把 `first` 写回第 1 步算出的同一地址，然后以 owned 值交付 `second`，最后才结束 exclusive loan。`Pair` 的两个字段各被消费恰好一次（一个写回，一个交付），`Pair` 本身不再析构其字段。
5. **所有权**：旧值的所有权已交给 `transform` 的 own 参数，原语不再析构它；写回的新值由 `place` 原有的 owner 负责。

第 1–4 步是 **lowering 的保证**，不是由 L0137 等调用方诊断间接推出的性质：即使所有权检查放行了某个调用，生成的代码也必须按这个次序执行。

**失败与提前退出**：

- 若某个实参的求值提前退出（例如实参表达式中的 `?` 传播、`return` 或 Abort），旧值不会被取出，`place` 保持原值，排在后面的实参也不再求值。
- `transform` 返回 `Pair(old, Err(e))` 或 `Pair(next, Err(e))` 时，原语同样先把 `first` 写回，再交付 `Err(e)`。原语不回滚，写回的值由 `transform` 决定；`R` 为 `Result` 时，交付值服从 [Guide 09「`Result` 必须被使用」](../guide/09-nullability-errors.md#result-必须被使用)。

`place` 在第 2 步到第 3 步之间暂时没有值。这段空洞不可被观察到，理由逐条对应现行规则：

| 可能观察空洞的途径 | 为什么不可能 | 依据 |
|---|---|---|
| `transform` 读写 `place` 或与之重叠的 place | 按第 1 步的两种顺序分别排除：`place` 在前时，`transform` 随后建立的重叠捕获与已建立的 exclusive loan 冲突；`transform` 在前时，它的活跃捕获阻止随后对 `place` 建立 exclusive loan。两种情况都报 L0135，所以到第 2 步时不存在指向 `place` 的活跃别名 | Guide 07 捕获规则，Guide 10 冲突矩阵 |
| `transform` 不返回新值就离开 | lambda 体中的 `return` 只退出最近的 lambda；正常完成路径必须交付 `Pair<T, R>`，由类型检查保证 | Guide 06、07 |
| `transform` 中途失败，调用方恢复执行 | Koven 没有可恢复异常；不可恢复错误终止进程（Abort），不展开栈，任何代码都看不到空洞 | Guide 04 |
| `transform` 逃逸、被保存或多次调用 | 原语同步调用一次、不保存；`transform` 是普通 Borrow 函数参数，借用闭包本就不能逃逸（L0137） | Guide 07 |
| 挂起或取消 | 现行版本没有挂起；协程属于 v3，不在现行版本 | Guide 15 |

两种顺序的 L0135 对照（`state`、`other` 为不同的局部 `var`，`merge` 只借用第二个参数）：

```kotlin
// place 在前：transform 的捕获与已建立的 exclusive loan 冲突
update(&state) { old -> merge(old, state) }                    // L0135，primary 为 lambda 中对 state 的捕获
// transform 在前：活跃捕获阻止随后建立 exclusive loan
update(transform = { old -> merge(old, state) }, place = &state)   // L0135，primary 为 &state
// 对照：不重叠的捕获在两种顺序下都合法
update(&state) { old -> merge(old, other) }
update(transform = { old -> merge(old, other) }, place = &state)
```

所以原评审稿中的“必须重新初始化”“不得重复析构”“禁止重叠访问”“不可逃逸”等合同，大部分已由现行规则或类型系统保证，不需要新的数据流分析。真正新增的只有原语自身：编译器识别受信任标准源的这一声明，按上表固定求值次序，并保证 lowering 中恰好调用一次、写回前不析构。

## 5. 对编译器与离线内核的影响

- **前端**：在 `OwnershipPrimitiveKind` 增加一类，由受信任标准源授权，方式同 `replace` / `swap`。调用点的所有权检查与普通调用相同：一个 Inout 实参加一个 Borrow 函数实参，捕获冲突沿用现有规则；L0133 的豁免只属于原语内部，与 `replace` 的豁免同理。
- **离线所有权内核**：调用方一侧就是 Inout 实参加闭包实参的调用，现有 `CallUnit` 的独占借用与冲突判定已足够；闭包体是一个以 own 参数开始、返回值交付新值的普通函数体，不需要“转换区域”或新的内核操作。
- **codegen**：原语展开为第 4 节第 1–4 步：一次地址计算、读出旧值、调用、写回同一地址、交付结果。即使不做任何优化，也必须正确拆开 `Pair`：`first` 写回、`second` 交付，各消费一次，`Pair` 外壳不触发字段析构。消除 `Pair` 的打包与拆包只是可选优化，不进入语言合同。

## 6. 已知限制与未决问题

1. **闭包不能消费捕获的移动专属值。** Koven 没有“只调用一次”的函数类型：借用闭包不能按值移出捕获，move 闭包可多次调用，同样不能安全消费捕获。因此 `old.advance(event)` 要求 `event` 是 `Copyable`，或 `advance` 只借用它。若需要消费捕获，属于另一项基底能力（一次性函数类型），不在本提案内。
2. **依赖“没有可恢复失败”。** 第 4 节的论证依赖 Abort 不展开栈、没有挂起与取消。将来若引入可恢复 panic、可取消挂起或协程中的 `transform`，必须重新审视本原语，届时可能需要禁止 `transform` 挂起，或在失败路径上写回占位值。
3. **只支持单个目标。** 多目标的同时更新可以组合 `swap` 或嵌套调用，暂不提供。
4. **命名**：评审倾向 `update` / `updateWith`。底层只做一套 lowering；`update` 是否为纯库封装，取决于第 2 节所述 `Pair<T, Unit>` 原生 ABI 与拥有式回调转发的验证结果。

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

验收至少包括：

- 状态机消费式转换、树节点旋转；
- 带析构的 `MoveOnly` 资源的转换：旧值、`Pair` 两个字段和写回值的析构次数恰好正确；
- 回调恰好调用一次的计数对照；
- 两种具名实参顺序（`place` 在前、`transform` 在前）下的求值次序，以及与 `place` 重叠的借用在两种顺序下都报 L0135；
- 实参提前退出时旧值不被取出、后续实参不求值；
- `Pair(old, Err)` 与 `Pair(next, Err)` 先写回再交付 `Err`，交付的 `Result` 被丢弃时按 Guide 09 报错；
- 闭包逃逸报 L0137；`transform` 内 Abort 不产生可观察状态；
- `replace` / `swap` 行为不变，普通 inout 移出仍报 L0133。
