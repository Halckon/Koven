# Koven V1 真实程序复写发现的编译器问题

以下优先级针对 #1004 快照。主干 [#1006](https://github.com/Halckon/Koven/pull/1006) 更新了类型检查和原生构建，需按同一输入重新确认未解决项。

**建议先处理 4 组所有权检查内部错误，再处理 15 组常见写法失败，最后补 5 组较窄的表达式组合。**
这 24 组按可复现的源码形态和修复验收范围划分。同一诊断可能来自不同位置，尚未证明有 24 个独立根因。

基线为 [main #1004](https://github.com/Halckon/Koven/commit/fcafd69b32ba986840e73d265c4bd348588f3521) 的 macOS ARM64 Release 编译器，SHA-256 前缀 `cd127a697c582f94`。
第 24 组来自 Ledger 交易草稿。保留历史编号，按优先级插入 P1。24 组均有双端代表用例。
初次复测使用 [SPEC-1540 分支](https://github.com/Halckon/Koven/commit/eebe23523ea1e2df66927a15a8ed5eb5df957712)，[28 个目标核查表](coverage.md)列出实际程序入口。
本次针对检查、构建及可运行的替代程序复测，未重跑 28 个程序的全部上游测试。未把复写程序输出错误认作编译器误编译。

| 顺序 | 当前风险 | 建议验收门槛 |
|---|---|---|
| P0 · 4 组 | 普通源码令 `check` 退出 2，用户拿不到正常源码诊断 | 先消除内部错误。合同允许的写法应能构建运行，超出合同的写法应得到带位置的诊断 |
| P1 · 15 组 | 常用控制流、容器访问和载荷处理失败，部分需要改写数据结构或借用范围 | 单文件、项目两种入口都核对直接写法和替代写法的行为，并复跑对应的真实程序 |
| P2 · 5 组 | 触发条件较窄，已有局部改写 | 对照最小语法差异，确保保留求值次数和析构顺序 |

macOS ARM64 与原生 Linux x86_64 的 **首批 160 条观测逐条一致**，包括运行结果和失败表现。四组 P0 均已双端复现。01、02、04 的 32 次观测另列。完整统计在文末。

按首次失败阶段统计，前端 5 组，构建 19 组。构建阶段 15 组只见 `UnsupportedNode`，
3 组只见 `InvalidModel`。第 09 组在不同缩减例中触发两种失败，单列一组。

### 按真实程序查找

| 涉及程序 | 问题编号及优先级 |
|---|---|
| Ledger | P0 01 嵌套下标实参。P1 05 错误退出、06 顺序容器迭代、07 Map 遍历、14 循环查键、24 可变形参的不同字段传参。P2 16 只读列表下标、17 返回值字段链、23 临时序列迭代中拼接对象字段 |
| tsort | P0 02 下标元素字段作 Map 键 |
| Rust Book HTTP 与线程池 | P0 03 短路读取错误、04 条件移动带析构的对象。P1 09 可空值类、10 下标接收者 |
| clox | P1 06 列表字段迭代、12 借用与错误传播、19 Map 字段删除 |
| GoAWK | P1 08 枚举证明、15 字符串构建时遍历载荷 |
| b3sum、jq | P1 05 条件参数与错误退出 |
| xsv、LevelDB | P1 05 xsv 退出实参、11 xsv 的 Result 合流、13 LevelDB 的 Map 字段查询、21 两级字段传参。P2 20 xsv 的闭包捕获 |
| pigz | P1 08 目录探测中的短路或、22 同一函数含 Result 局部量与嵌套迭代 |
| 单独缩减的枚举例 | P2 18 括号包裹已判型的接收者 |

同一编号可以涉及多个程序。有些问题来自对真实写法的进一步缩减，不能据此判定整个程序无法运行。

### 按失败阶段安排修复

| 排查入口 | 对应编号 | 第一步 |
|---|---|---|
| 前端所有权检查 | 01–04 | 把四组最小例加入回归，分别检查实参位置、下标键、短路分支、条件移动与析构 |
| 前端类型与控制流 | 08 | 分开验证短路右侧和守卫返回后的枚举证明，保留不可读载荷的反例 |
| 原生构建报 InvalidModel | 05、09 的无通道对照、11、24 | 追踪错误出口和分支合流时每个值的可用性，另查 24 的两个字段借用来源 |
| 原生构建报 UnsupportedNode | 06、07、09 的通道例、10、12–23 | 优先复核 07 已有分支，随后覆盖容器迭代、接收者和借用来源，再处理局部表达式 |

先修 01–04。下一批并行验证 07 的已有成果和 05、11、12 的错误出口，随后处理其余 P1，最后处理 P2。09 有两种失败表现，统计仍计一组。

优先级用于安排修复。P0 不代表已经观察到错误机器码或数据损坏。下文的“构建失败”均指前端 `check` 成功，原生 `build` 拒绝。除特别注明外，错误均在单文件和项目两种入口复现。

## P0　所有权检查内部错误

| 编号 | 程序、触发条件与直接证据 | 现象 | 已验证的绕路和代价 |
|---|---|---|---|
| 01 | Ledger 同时传递 `entries[i].name` 和 `entries[i].posts[j]`。[原例](../../docs/archive/specs/1437-ledger-reports-and-word-counts.md) | `invalid compilation-unit argument place 17:18`。下标、字段、再下标的组合不能作为调用实参。见[当前位置表示](../../docs/architecture/indexed-copy-field-read.md) | 先把一条 Entry 交给函数，再读两个字段，输出 `lot42`。增加辅助调用，无需复制整个列表 |
| 02 | 从 [tsort 原例](https://github.com/Halckon/Koven/blob/1acda016f2784af1ed9c27faf22a32bf3b045143/bench/v1/repro/map_index.ko)扩展。Map 键来自列表元素字段，例 `ids[tokens[pos()].name]`、`tokens[pos()].name in ids`。[原始边界](../../docs/archive/specs/1424-v1-survey-repairs.md) | `deferred codegen facts`。把第一个表达式的下标改为常量 0 仍失败。已修的 `ids[tokens[0]]` 不含字段 | 成员判断改为 `ids.contains(tokens[pos()].name)`，取值先复制键再下标查询。两条路径都只打印一次 `read`。复制字符串有成本，直接借用该动态字段另报 L0162 |
| 03 | Rust Book HTTP 服务器接受连接的循环，在短路条件中使用 `connection.error`。[直接](book-probes/direct/reduced.ko) · [替代](book-probes/alternative/reduced.ko) | `deferred codegen facts`。探针入口为空，只能证明编译阶段差异 | 在 Err 分支先绑定错误再判断。增加局部绑定，真实连接另见[线程池回放](../../docs/archive/specs/1498-v1-rust-book.md) |
| 04 | 从服务器问题另行缩减出的资源类。局部对象带 `deinit`，仅在一个分支移走。[原例说明](../../docs/archive/specs/1498-v1-rust-book.md) | 常量与动态条件都报 `deferred codegen facts`。移除析构、两臂均移动或不移动时可运行，不能由同一错误文本断定与 03 同根 | 在本例中给移动分支加提前返回能构建并运行。只有无需执行后续逻辑时才可这样写。修复时应额外断言两条路径都只析构一次 |

### P0 最小复现

[复测脚本](p0_probes.py)同时覆盖单文件和项目入口。01 对照 [嵌套实参](additional/nested.ko) 和 [浅层实参](additional/shallow.ko)，
02 对照 [字段键](additional/index.ko) 和 [显式保存键](additional/tempkey.ko)，04 对照 [条件移动](additional/dynamic.ko)
和 [分支提前返回](additional/resource_helper.ko)。03 复用上面的原书探针。
16 份补充源码在 macOS 和原生 Linux 各得到 18 次检查内部错误和 14 次对照运行。04 使用空析构函数，只证明构建和退出行为。


01 的直接写法如下。对照写法把 `entries[i]` 传给 `single(e: Entry, j: Int)`，在函数内调用 `show(e.name,e.posts[j])`。

```kotlin
class Item(val n: Int)
class Entry(val name: String, val posts: MutableList<Item>)

fun show(name: String, x: Item): Unit { println(name+x.n.toString()) }
fun first(entries: MutableList<Entry>, i: Int, j: Int): Unit {
    show(entries[i].name,entries[i].posts[j])
}
fun main(): Unit {
    val items = mutableListOf(Item(42))
    val entries = mutableListOf(Entry("lot",items))
    first(entries,0,0)
}
```

02 的 `pos()` 带可见副作用。修复后应依次打印 `read` 和 `1`，且只求值一次。

```kotlin
class Token(val name: String)
fun pos(): Int {
    println("read")
    return 0
}
fun main(): Unit {
    val ids = mapOf("alpha" to 1)
    val tokens = listOf(Token("alpha"))
    val n = ids[tokens[pos()].name] ?: -1
    println(n.toString())
}
```

03 可直接检查[原例](book-probes/direct/reduced.ko)和[先绑定错误的对照](book-probes/alternative/reduced.ko)。两者入口为空，验收时还要在真实线程池中复测超时和退出路径。

04 即使运行时传入 false，也在静态检查阶段失败。

```kotlin
class Item { deinit() {} }
fun work(take: Boolean): Unit {
    val item = Item()
    if (take) { val x = item }
}
fun main(): Unit { work(false) }
```

## P1　常用写法被拒绝

| 编号 | 受影响程序与复现 | 失败阶段和定位 | 已验证的绕路及代价 |
|---|---|---|---|
| 05 | b3sum、jq、Ledger 等命令行错误处理。[末位条件参数](lowering/arg_last.ko)、[后续分支](lowering/second_empty.ko)、[错误选择](lowering/error_detail.ko)、[用法提示](lowering/usage_prefix.ko)、[写 stderr](lowering/detail.ko)、[相邻赋值](lowering/assign_exit.ko) | 条件字符串与 `Nothing` 出口组合，六个直接例均构建报 `InvalidModel`。尚未证明共享同一个控制流错误 | [先绑定实参](lowering/bound_arg.ko)、[提前退出](lowering/early_error.ko)、[分支赋值](lowering/assign_exit_alt.ko)或[提取 Unit 函数](lowering/detail_alt.ko)。需改控制流或增加调用 |
| 06 | Ledger 成本分摊、clox 捕获计数。[整根 inout 容器](iteration_probe.py)和[对象的列表字段](clox-probes/direct/inout_loop.ko)直接 `for` | `MutableList`、`List`、`Array` 全部构建报 `UnsupportedNode`。已定位[独占访问迭代限制](../../docs/archive/specs/1526-v1-program-replay.md)及[字段变体](../../docs/archive/specs/1501-v1-clox-repl.md) | 整根容器可[改用只读形参](iteration_probe.py)。clox 保留 inout 参数，[先借用列表字段再遍历](clox-probes/alternative/inout_loop.ko)。MutableList 和 Array 也可用下标。List 另见 16 |
| 07 | Ledger 期初余额、报价和报表选项。Map 在 [inout](ledger-probes/direct/map_iteration.ko)、[inout 且值为 class](ledger-probes/direct/quote_slot.ko)、[字段](ledger-probes/direct/map_field.ko)、[借用别名](ledger-probes/direct/map_alias.ko)上解构遍历 | 四种均构建报 `UnsupportedNode`。[另一分支](../../docs/archive/specs/1530-v1-ledger-report-coverage.md)已验证普通 inout、字段和别名，当前主干四种仍拒绝 | [只读形参](ledger-probes/alternative/quote_slot.ko)输出 `AAPL`。不复制表，仍有线性扫描。优先复用已验证实现，类值版另验 |
| 08 | GoAWK 错误路径。稳定 Result 在[局部短路或](goawk-probes/direct/short_or.ko)、[参数短路或](goawk-probes/direct/param_or.ko)和[参数守卫返回](goawk-probes/direct/param_split.ko)后读取 error | 唯一一组在普通前端诊断阶段列为 P1 的问题。三例均报 L0113。[Guide 06](../../docs/guide/06-blocks-control-flow.md)规定短路右侧接收左侧为假的事实。需要区分短路传递和参数守卫后的剩余 case 证明 | 局部量用[分开的守卫](goawk-probes/alternative/short_or.ko)。参数用[穷尽 when](goawk-probes/alternative/param_split.ko)或正向判型。无需复制载荷 |
| 09 | Rust Book 线程池。[接收带 String 的 value class](book-probes/direct/basic.ko)后在非空分支读字段 | 通道例构建报 `UnsupportedNode`，改读数字字段仍失败。去掉通道、直接构造可空值会报 `InvalidModel / MissingFact`。两个失败点需分别回归 | [非空分支重新绑定](../../docs/archive/specs/1498-v1-rust-book.md)再读，保留值类并输出 `ok`。改普通 class 也能通过，但会改变对象表示 |
| 10 | Rust Book 线程池。[下标调用 inout 方法](book-probes/direct/index-mini.ko)、[队列元素直接 send](book-probes/direct/send-index.ko) | 均构建报 `UnsupportedNode`。数组上的可变方法也失败。本次两个只读 `Peer.number()` 对照已恢复 | [取出修改再放回](book-probes/alternative/index-mini.ko)会移动元素，实际列表还要保持原顺序。send 可[借用给函数](book-probes/alternative/send-index.ko) |
| 11 | xsv 索引错误。[if 生成带 String 的 Result](xsv/probes/direct.ko)，判型后无条件退出 | [最小例](xsv/probes/minimal.ko)和实际形态均构建报 `InvalidModel`。[断点](../../docs/archive/specs/1502-v1-xsv-join.md)曾观测 SSA 所有权校验 `ValueUnavailable`，更早的错误消费位置待查 | [独立函数返回 Result](xsv/probes/alternative.ko)，输出 `e`。与 05 分开验收 |
| 12 | clox 求值器。[分支借用后返回](clox-probes/direct/borrow_try.ko)，另一条路径随后使用 `?` | 构建报 `UnsupportedNode`。[历史断点](../../docs/archive/specs/1501-v1-clox-repl.md)发现已返回分支的借用结束位置与当前错误传播点不符 | [把借用提到判断前](clox-probes/alternative/borrow_try.ko)，输出 3 和 0。延长源码借用范围，需检查中间是否有写入 |
| 13 | LevelDB 日志恢复。[this.latest.requireValue](leveldb-probes/direct/map_receiver.ko) 的接收者是 Map 字段 | 构建报 `UnsupportedNode`。[历史断点](../../docs/archive/specs/1501-v1-clox-repl.md)定位到字段接收者未通过借用来源检查。与 14 的键表达式不同 | [将 Map 借给自由函数](leveldb-probes/alternative/map_receiver.ko)，输出 `ok`，不复制整张表 |
| 14 | Ledger 换算。[if 或 while 中以 a.next 查表](map_key_probe.py)，随后重新赋值给 a | 两个变体均构建报 `UnsupportedNode`。无循环、无重赋值的独立缩减现在能运行，不能把所有字段查键都标为失败 | `borrow val key = a.next` 后查表或显式 clone，两版均输出 3。优先局部借用，成本证据见下 |
| 15 | GoAWK 路径拼接。[buildString 内直接遍历 parts.success](goawk-probes/direct/split_parts.ko) | 前端已接受载荷，构建报 `UnsupportedNode`。与 08 的类型检查拒绝分属不同阶段 | [先绑定局部量再遍历](goawk-probes/alternative/split_parts.ko)，两个入口均输出 `ab`，无需再创建列表 |
| 19 | clox 交互解释器。[MutableMap 字段直接删除](map-remove-probes/direct/remove.ko) | 单文件、项目的 `check` 均通过，`build` 均报 `UnsupportedNode`。键值均为 Int 即可复现，无需绑定返回值。与 13 的只读查询分开验收 | [把字段传给 inout 函数](map-remove-probes/alternative/remove.ko)，两种入口均输出 0。增加一次辅助调用，不复制 Map。未单独计时 |
| 21 | LevelDB 通过两级字段向只读函数传参。[直接传入 catalog.meta.live](nested-probes/direct/nested_arg.ko) | 单文件与项目检查通过，构建报 `UnsupportedNode` | [先绑定借用](nested-probes/alternative/nested_arg.ko)或[用函数转发](nested-probes/alternative/forward.ko)均输出 0。前者无需复制或新增调用 |
| 22 | pigz 目录查询。同一函数有 Result 局部量，while 内用 for 遍历数组 | 即使[遍历独立数组](loop-probes/direct/scalar.ko)，仍通过检查、构建报 `UnsupportedNode` | [传数组给只读函数](loop-probes/alternative/payload.ko)，将嵌套遍历与 Result 分开。增加一次函数调用，无需复制数组，未测耗时 |
| 24 | Ledger 生成交易草稿时，从同一 `inout` 形参[读取一个字段并传出另一个可写字段](sibling-probes/direct/map.ko) | 前端通过，构建报 `InvalidModel`。颠倒实参顺序也能复现 | 先用 [borrow val](sibling-probes/alternative/map.ko) 绑定只读字段再调用，无需复制整个容器 |

### 第 24 组的最小复现

```kotlin
class Book(val names: MutableMap<String,String>, var styles: MutableMap<String,String>)
fun record(names: MutableMap<String,String>, inout styles: MutableMap<String,String>): Unit {
    styles["test"] = names.size.toString()
}
fun draft(inout book: Book): Unit {
    record(book.names,&book.styles)
}
fun main(): Unit {
    var book = Book(mutableMapOf(),mutableMapOf())
    draft(&book)
    println(book.styles.size.toString())
    showStyle(book.styles)
}
fun showStyle(styles: MutableMap<String,String>): Unit {
    println(styles.requireValue("test"))
}
```

[Guide 10](../../docs/guide/10-ownership-borrowing-drop.md)允许对同一对象可证明不重叠的不同字段分别借用。
[列表](sibling-probes/direct/list.ko)、[字符串](sibling-probes/direct/string.ko)与
[反向传参](sibling-probes/direct/reverse.ko)均失败，四例无需条件分支、错误退出或枚举载荷。
把根换为[本地变量](sibling-probes/alternative/root.ko)或把字段换为[整数](sibling-probes/alternative/int.ko)可运行。

[交易草稿](programs/ledger-matching.patch)在写入样式表之前先借用名称表与换算表。
每个只读字段增加一次显式局部绑定，需保留借用范围，未测耗时。
Map 和列表对照均核对写入后的大小为 1、保存的值为字符串 `0`。Map 由只读辅助函数检查内容，
避免直接把字段的借用结果继续传给打印函数时触发 L0164。修复验收要同时核对写入结果和反向传参，
并保留同一字段的冲突诊断。尚不能仅凭错误文本归入第 05、09 或 11 组。

### 第 22 组的最小复现

```kotlin
fun main(): Unit {
    val scan: Result<Int, Int> = Ok(1)
    val entries = arrayOf(1)
    var j = 0
    while (j < 1) {
        for (entry in entries) { println(entry.toString()) }
        j = j + 1
    }
}
```

[直接例](loop-probes/direct/result.ko)里的 `scan` 甚至没有被使用。两种入口的 `check` 都通过，
`build` 报 `UnsupportedNode`。单文件退出 2，项目退出 1。
[去掉 Result 局部量](loop-probes/alternative/result.ko)、[换成字符串](loop-probes/alternative/string.ko)
或[去掉外层循环](loop-probes/alternative/single_loop.ko)都输出 1。

[pigz 列表](programs/pigz-list.patch)先扫描父目录，再按压缩后缀的优先级遍历目录项。
[直接遍历载荷](loop-probes/direct/payload.ko)、提前绑定 [val](loop-probes/direct/bound.ko)
或 [borrow val](loop-probes/direct/borrowed.ko) 均失败，第 15 组的改写不足以解决该例。
[单层遍历载荷](loop-probes/alternative/single_payload.ko)与[循环内只读大小](loop-probes/alternative/access.ko)均成功。
这与第 08 组在 `check` 阶段的短路或拒绝可以分开复现。修复时应保留外层循环和未使用的局部量，
同时核对嵌套遍历的次数及顺序。当前证据只能划定触发范围。

### 第 21 组的最小复现

```kotlin
class Descriptor(val live: MutableMap<Int,Int>)
class Replay(val meta: Descriptor)
fun emit(live: MutableMap<Int,Int>): Unit = println(live.size.toString())
fun main(): Unit {
    val catalog = Replay(Descriptor(mutableMapOf<Int,Int>()))
    emit(catalog.meta.live)
}
```

这段代码不遍历 Map，也不调用 Map 的可变方法。[完全不用形参](nested-probes/direct/unused.ko)
仍无法构建。将字段换成 [MutableList](nested-probes/direct/list.ko)、[Array](nested-probes/direct/array.ko)
或[普通类](nested-probes/direct/cell.ko)也能复现。
[只传一层字段](nested-probes/alternative/shallow.ko)、[直接读取 size](nested-probes/alternative/size.ko)、
[传 Int](nested-probes/alternative/int.ko) 和[传 String](nested-probes/alternative/string.ko)都能运行。

[实际复写](programs/level-snapshot.patch)先绑定 `borrow val live = catalog.meta.live` 再传参，避免复制整张表。
持有借用期间不能修改对应集合。修复时需核实两层字段的借用来源和实参传递，
与 07 的迭代、13 的字段接收者及 17 的临时结果链分别验证。诊断相同尚不足以判断是否同根。

### 第 05 组的整数实参对照

xsv 跳转到带 BOM 的记录后，如果列数不符，需要打印已写出的内容并报告位置。
[整数加法](lowering/arith_direct.ko)即可复现。函数签名为 `fail(s: String, n: Int): Nothing`，
调用 `fail("x", 1+1)` 时检查通过，构建报 `InvalidModel`。此例不需要条件字符串或容器。
[提前计算](lowering/arith_prebound.ko)或[交换形参和实参](lowering/arith_swap.ko)都能运行。
[改成 Unit 返回](lowering/arith_unitresult.ko)和[首参也改成数字](lowering/arith_numeric.ko)只用于缩小范围。
实装预先绑定记录号和位置，不额外复制表。这些结果尚不能证明与 05 的其他错误出口同根。

### 第 19 组的复现与定位

```kotlin
class M(var map: MutableMap<Int,Int>)
fun main(): Unit {
    var m = M(mutableMapOf(1 to 2))
    m.map.remove(1)
    println(m.map.size.toString())
}
```

clox 需要在对象覆盖原标量时删除旧快照，否则下一次读取可能得到过期值。将删除放在独立函数中，
通过 `&vm.scalars` 传入可变表，即可保留原来的删除操作。复测应同时覆盖删除已存在的键、
不存在的键、返回值被使用与忽略，以及实际捕获会话。

[可变接收者筛选](https://github.com/Halckon/Koven/blob/fcafd69b32ba986840e73d265c4bd348588f3521/crates/lang-codegen/src/ssa/refine/subset/map.rs#L526-L575)
调用 `mutable_container_binding`，
[构建路径](https://github.com/Halckon/Koven/blob/fcafd69b32ba986840e73d265c4bd348588f3521/crates/lang-codegen/src/ssa/refine/build/map.rs#L487-L501)
要求具名容器。第 13 组则经过[共享借用来源检查](https://github.com/Halckon/Koven/blob/fcafd69b32ba986840e73d265c4bd348588f3521/crates/lang-codegen/src/ssa/refine/subset/range_borrow.rs#L431-L450)。
这是源码定位线索，未通过断点证明两者共用根因。

## P2　局部表达式组合

| 编号 | 受影响程序与复现 | 失败与可用对照 |
|---|---|---|
| 16 | Ledger 容器探针中的 [inout List 下标读取](iteration_probe.py) | 直接读两个元素、下标循环均构建报 `UnsupportedNode`。单读 size 可运行，MutableList 与 Array 的下标版本均输出 3。只读场景去掉 inout。不可用“改下标循环”笼统解决 06 |
| 17 | Ledger [函数返回值字段链](map_key_probe.py) `make().n.toString()` | 构建报 `UnsupportedNode`。先绑定返回对象或先保存数字字段都输出 3。直接构造 `Value(3L).n.toString()` 已可运行 |
| 18 | 枚举载荷。[正向判型后加括号](../../docs/archive/specs/1424-v1-survey-repairs.md) | 在 `enum class E { A, B(b: Int) }` 上，`if (x is E.B) return (x).b` 构建报 `UnsupportedNode`，去掉括号后输出 42。与守卫合流丢失证明的旧问题不同 |
| 20 | xsv 切片。[在 buildString 内创建数组](capture-probes/direct/array.ko)，初始化闭包捕获字符 | `check` 通过，构建报 `UnsupportedNode`。[将字符移到外层](capture-probes/direct/outer.ko)仍失败。[抽取函数](capture-probes/alternative/array.ko)和[无捕获对照](capture-probes/alternative/literal.ko)都输出 a |
| 23 | Ledger 多行累计金额。直接遍历 [lines()](temporary-probes/direct/lines_field.ko) 或 [listOf](temporary-probes/direct/list_field.ko) 的临时结果，拼接对象的字符串字段 | `check` 通过，构建报 `UnsupportedNode`。[先给序列命名](temporary-probes/alternative/lines_field.ko)即可运行，避免[逐行复制字段](temporary-probes/alternative/lines_clone.ko) |

### 第 23 组的最小复现

```kotlin
import koven.text.*

class Value(val text: String)

fun main(): Unit {
    val part = Value("!")
    for (line in "a\nb".lines()) {
        println(line + part.text)
    }
}
```

[报表中的累加写法](temporary-probes/direct/lines_join.ko)也能复现。对象在循环外创建或在循环内由函数返回均可触发。
[直接打印字段](temporary-probes/alternative/lines_print.ko)正常。[改写](temporary-probes/alternative/lines_join.ko)
把行序列先绑定为 `val rows = sum.lines()`，再遍历一次，累计输出 ab。只增加一次局部绑定，尚未测量耗时。
验收时要核对两行输出的顺序、字段拼接和累加，保留[旧行迭代回归](ledger-probes/direct/lines.ko)。
该例无需独占形参、枚举载荷或嵌套循环，与第 06、15、22 组的缩减边界不同。

### 第 20 组的最小复现

```kotlin
import koven.text.*
public fun main(): Unit {
    println(buildString { b ->
        val x = 'a'
        val a = Array<Char>(1) { i -> x }
        b.append(a[0])
    })
}
```

把数组构造移到 `chars(x: Char)` 后仍由初始化闭包捕获形参，已能运行。
实际[切片实现](programs/xsv-slice.patch)改为在原字符数组上从记录偏移重新扫描，
省去原方案的尾部复制。在遇到需要重置 BOM 的索引跳转时仍需重新解析尾部。未测耗时。

## 哪些已有修复证据

- [冻结 V1 的 33 个编译器原例](../../docs/archive/specs/1424-v1-survey-repairs.md)按 11 类修复。原先有 3 个检查阶段内部错误、3 个前端误拒、[5 个 InvalidModel、22 个 UnsupportedNode](https://github.com/Halckon/Koven/blob/1acda016f2784af1ed9c27faf22a32bf3b045143/bench/v1/repro_cases.py#L40-L70)。覆盖了元素投影、Map 查询借用、替换顺序与析构、借用和循环退出、字段容器、字符串重借用、枚举载荷、临时对象及同步闭包。归档已逐例验收，**本轮没有重跑该历史集合**。同一归档后续还记录可空错误字段传参、枚举守卫后重复判型的修复。
- [Ledger 临时行序列](ledger-probes/direct/lines.ko)中提前返回并传入 inout，现已输出 `ok`。[前后同源记录](../../docs/archive/specs/1534-v1-ledger-eval.md)中，54 次观测只有此例的两种入口从构建拒绝转为运行。
- [线程池及相邻缩减](../../docs/archive/specs/1498-v1-rust-book.md)原有 20 份源码。本轮核对 40 条实际编译输入摘要。普通只读下标调用两例、无循环的独立 Map 字段查键、构造器临时对象链共四例由原先构建失败变为双入口运行，输出分别为 7、7、3、3。该比较只确定两个快照之间的变化，不归因给某一个 PR。
- 另一工作树的 Map 遍历结果只作为复用线索，见 07。带 `String` 的 value class 与去掉该字段的正向对照也不能互相替代。

## 不计入上述 24 组

| 类型 | 证据和边界 |
|---|---|
| 语言或借用能力范围 | Ledger [深层字段比较](ledger-probes/direct/nested.ko)和[正则外层元素借用后内层迭代](../../docs/archive/specs/1473-v1-record-replay.md)报 L0164，已有结构化拒绝。分别把 Entry 或容器传给辅助函数。与 01 的内部错误区别处理。常量 `while (true)` 的返回检查 L0088 可用[显式 loop](lowering/loop_direct.ko)或补末尾返回，按[现有规则](../../docs/archive/specs/1534-v1-ledger-eval.md)单列 |
| 按设计拒绝及待明确合同 | [按值移出 MoveOnly Map 元素](ledger-probes/direct/map_index.ko)报 L0136，使用 requireValue 借用。跨线程交付借用值、无可转移证明的闭包、复制 Receiver 均不能当作编译器缺陷。TcpStream 跨线程的资源约束仍需单独明确，见[原书线程池](../../docs/archive/specs/1498-v1-rust-book.md) |
| 标准库与运行时 | [getenv](book-probes/direct/env.ko) 未导出，wc 还缺描述符元数据，普通文件列宽仍需宿主提示。缺失路径和非目录共用 NotFound，GoAWK、minigrep、[cat、tsort](programs/command-errors.patch) 要回查父目录。对符号链接或目录快照不完整时，只能保留粗略诊断。clox 实时输入无法保留全部行终止和非法字节。countwords 整体读入时必须等到 EOF 才能拒绝超长词。字符分类在导入 koven.text 后可用。见[程序边界](coverage.md) |
| 复写差异和性能线索 | Ledger 金额、Kilo 编辑、GoAWK 文件保护差异需分别对照上游。PLB2 的[调试槽写入及离线优化](../../docs/archive/specs/1528-v1-stream-costs.md)是性能调查，尚不能据此断言默认构建生成错误结果 |

pigz 的 `x?.toUByte()` 被诊断为 L0165。[传播语法](../../docs/guide/09-nullability-errors.md)
要求将传播结果分组为 `(x?).toUByte()`，或先绑定 `val value = x?`。两种写法都验证了成功和错误路径。
文件类型检查缺少单路径不跟随链接的元数据接口，需用父目录快照，见[核查表](coverage.md)。这两项均不计入编译器问题。

## 绕路代价与复测方法

[Ledger 查键历史数据](../../docs/archive/specs/1497-v1-exchange-patterns.md)中，每批 20 万次查找，借用键和复制键的中位耗时分别为 41.31 对 44.84 ms、39.72 对 47.62 ms，样本有噪声。
这两组都是绕路实现，直接写法无法构建，不能计算相对于直接写法的损失。其他条目只记录已见的额外操作，不把源码调用层数直接换算成运行耗时。

在包含本批复写的仓库根目录执行，`CLI` 指向候选 kovenc。以下只运行定向探针，不启动性能测试。

```sh
d=bench/v1-repairs
out=$(mktemp -d)
python3 -B "$d/book_probes.py" "$CLI" "$out/sibling.json" --sibling
python3 -B "$d/book_probes.py" "$CLI" "$out/temporary.json" --temporary
python3 -B "$d/book_probes.py" "$CLI" "$out/loop.json" --loop
python3 -B "$d/book_probes.py" "$CLI" "$out/nested.json" --nested
python3 -B "$d/book_probes.py" "$CLI" "$out/payload.json" --payload
python3 -B "$d/book_probes.py" "$CLI" "$out/capture.json" --capture
python3 -B "$d/conditional_exit.py" "$CLI" "$out/arithmetic.json" --arithmetic
python3 -B "$d/p0_probes.py" "$CLI" "$out/p0.json"
python3 -B "$d/book_probes.py" "$CLI" "$out/book.json"
for suite in ledger leveldb clox goawk; do
    python3 -B "$d/book_probes.py" "$CLI" "$out/$suite.json" "--$suite"
done
python3 -B "$d/iteration_probe.py" "$CLI" "$out/iteration.json"
python3 -B "$d/map_key_probe.py" "$CLI" "$out/keys"
python3 -B "$d/conditional_exit.py" "$CLI" "$out/conditional.json"
python3 -B "$d/conditional_exit.py" "$CLI" "$out/ledger_exit.json" --ledger
python3 -B "$d/xsv/verify_probes.py" "$CLI" "$out/xsv.json"
# 第 19 组单列，保留前批 160 条观测的原始口径。
python3 -B "$d/book_probes.py" "$CLI" "$out/map-remove.json" --map-remove
```

**脚本退出 0 只说明结果符合当前探针允许的范围。** 对每条检查 `check`、`build`、诊断与实际输出。直接实现能运行后再复核退出码、双流、文件结果、析构次数和带副作用表达式的求值次数。替代实现与负向样例必须保持原有结果。

| 本次命令组 | 双入口观测数 | 结果 |
|---|---:|---|
| book / ledger / leveldb / clox / goawk | 24 / 26 / 4 / 8 / 16 | 36 次运行，22 次 UnsupportedNode，2 次检查内部错误，6 次 L0113，另 12 次按合同或能力边界拒绝 |
| iteration / map_key | 30 / 12 | 26 次运行，16 次 UnsupportedNode |
| conditional_exit 默认 / --ledger | 20 / 14 | 20 次运行，12 次 InvalidModel，2 次 L0088 |
| xsv | 6 | 2 次运行，4 次 InvalidModel |

第 19 组另行在 macOS ARM64 和原生 Linux x86_64 各取得 4 条观测。直接写法的单文件构建退出 2、项目构建退出 1，替代写法均构建成功并运行。这 4 次未计入下述历史数据。

表中共 160 次观测，84 次运行，38 次 UnsupportedNode，16 次 InvalidModel，2 次检查内部错误，6 次 L0113，另有 14 次规则或能力边界拒绝。仅 03 属于表内的检查内部错误，另外三组 P0 来自补充复测。

另行核对的归档缩减、P0 例子与语法对照有重合，不累加到此表。首轮 Map 键探针在构建借用对照时超时，换用新输出目录重跑，最终 12 次结果均已取得。

### 原生 Linux x86_64 复核

[SPEC-1541 回执](../../docs/archive/specs/1541-v1-terminal-search.md)与
[Actions 52467264048](https://github.com/Halckon/Koven/actions/runs/52467264048)
绑定验证提交 `6160ee90b` 和累计复写 `d1aa588a2`，编译器源码仍与主干 `fcafd69b3` 一致。
已对照 74 个输入文件摘要和上表全部 160 条观测。两端各条的阶段、诊断分类和运行结果一致，
包括 03 的两次检查内部错误。补充 43 份源码的 86 次观测中，01、02、04 已在后续批次复核。
这里的跨平台一致包括错误复现，不表示这些问题已修复。

第 19 组的 [Actions 52481902181](https://github.com/Halckon/Koven/actions/runs/52481902181)
使用验证提交 `fd5804dbf` 和累计复写 `2bf33b9ba`。已比对两端全部 4 次观测，包含源码摘要、检查与构建状态、失败阶段和替代写法输出。
详见 [SPEC-1544 回执](../../docs/archive/specs/1544-v1-clox-and-ties.md)。

[原生 Linux 的 P0 补测](../../docs/archive/specs/1545-v1-command-errors.md)用 `f9a083d50`
验证 `acab118c6`。01、02、04 共 32 条观测与本机一致，18 条内部错误、14 条运行对照。
这 32 条属于 86 条补充观测的子集。

本批 macOS ARM64 单文件和项目分别测试。第 18 组 6 条观测与原补充材料一致，
其中[括号接收者](payload-probes/direct/paren.ko)的两次构建失败，去掉括号与重复判型均输出 42。
第 20 组 8 条观测含 4 次构建失败、4 次对照运行。第 05 组的整数变体 10 条观测含
2 次构建失败、8 次按预期运行后退出 2。这里的程序退出 2 与编译器内部错误无关。

[原生 Linux 回放](../../docs/archive/specs/1546-v1-slice-stats-graph.md)已核对上述 24 条观测。
01–20 均有双端代表用例。第 18 组的 6 条属于早期 86 条补充观测，不重复计数。

第 21 组另在 macOS ARM64 复测 11 份源码。22 次检查通过，10 次直接写法构建失败，
12 次对照运行得到预期输出。单文件与项目的构建失败分别退出 2 和 1。未测耗时。

[第 21 组原生 Linux 回执](../../docs/archive/specs/1547-v1-leveldb-snapshot.md)与上述 22 条观测逐项一致。
至此 21 组均有双端代表用例，尚有缩减变体只在 macOS 复测。

第 22 组在 macOS ARM64 核对 11 份源码、22 条双入口观测。检查均通过。
5 个直接例共 10 次构建拒绝，6 个对照共 12 次运行，均输出 1。与第 21 组各自独立计数。

[第 22 组原生 Linux 回执](../../docs/archive/specs/1548-v1-png-pigz.md)与上述 22 条观测逐项一致。

第 23 组在 macOS ARM64 复测 8 份源码、16 条双入口观测。全部通过检查，3 个直接例共 6 次构建拒绝，
单文件退出 2，项目退出 1。5 个对照共 10 次运行，输出与预期一致。

[第 23 组原生 Linux 回执](../../docs/archive/specs/1549-v1-ledger-lots.md)的 16 条观测与 macOS 逐条一致。

第 24 组 macOS ARM64 复测 10 份源码、20 条观测。两种入口的检查均通过。
4 个直接例共 8 次构建拒绝，单文件退出 2、项目退出 1。6 个对照共 12 次运行，输出均符合预期。

[第 24 组的原生 Linux 回执](../../docs/archive/specs/1550-v1-ledger-matching.md)与 macOS 的 20 条观测逐项相同，
包括直接写法的 8 次构建拒绝和对照写法的 12 次运行。两端一致表示复现了同一行为。
