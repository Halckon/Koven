# 当前 Koven 可执行 tour

> **性质**：当前教程 · **状态**：current · **读取时机**：运行最小示例时 · **唯一真源**：本页源码，Guide 定义语义

本页依据现行 [Guide](../guide/README.md)，展示已验的能力组合。每个具名 Koven fence 都已在库存登记。
可执行与诊断示例都有输出合同。
单文件例使用 `kovenc build source.ko -o program`，运行生成产物，再使用 `kovenc run source.ko`。
输出合同见 `examples.json`；尚未执行的恢复验收不会标为通过。

## hello

```koven hello
fun main(): Unit { println("Hello, Koven!") }
```

## strings

```koven strings
fun main(): Unit { val text = "你好"; println(text.clone() + " Koven") }
```

## branch

```koven branch
fun main(): Unit { if (2 + 3 == 5) { println("five") } else { println("wrong") } }
```

## function

```koven function
fun greeting(): String = "function"
fun main(): Unit { println(greeting()) }
```

## constant

```koven constant
const val answer: Int = 42
fun main(): Unit { if (answer == 42) { println("constant") } }
```

## iteration

```koven iteration
fun main(): Unit { for (value in arrayOf(1, 2, 3)) { if (value == 2) { println("two") } } }
```

## arguments

```koven arguments
fun main(args: Array<String>): Unit { for (arg in args) { println(arg) } }
```

## 函数引用与路径拼接

下列原样探针在 Guide v0.52 本地候选的 macOS arm64 和 Linux x86_64 上通过单文件和项目入口。
可用候选的 `kovenc run` 运行链接中的 `.ko` 文件。

- `::inc` 取得顶层函数 `inc` 的函数值。经函数值调用 `f(1)` 得到 `2`，探针输出 `fnref`。
  [探针源码](../../conformance/probes/q03_fn_ref.ko) · [函数引用规则](../guide/07-calls-lambdas-closures.md#顶层函数引用)
- 显式 `import koven.io.Path` 后，`Path.join("dir", "file.txt")` 成功得到 `dir/file.txt`。
  探针匹配返回的 `Result` 后输出 `io-path`。
  [探针源码](../../conformance/probes/z07_io_path_join.ko) · [路径拼接规则](../guide/13-program-runtime-standard-library.md#pathjoin-词法拼接)

## borrowing

普通参数自动借用；调用后 owner 仍可再次使用。

```koven borrowing
class Cell(val text: String)
fun inspect(cell: Cell): Unit { println(cell.text) }
fun main(): Unit { val cell = Cell("borrowed"); inspect(cell); inspect(cell) }
```

## box-payload

读取 `box.value` 时，Copyable 的 `Reading` 得到独立副本 `snapshot`。持有 `String` 的 `Label` 则从同一个 Box 两次
借给同步函数。两次调用各输出一行标签，随后输出 `reading 18`。
[Guide 11 的 Box 访问规则](../guide/11-copyability-layout-construction.md#内建-box-身份与实参边界)

```koven box-payload
value class Reading(val amount: Int)
value class Label(val text: String)

fun showLabel(label: Label): Unit {
    println(label.text)
}

fun main(): Unit {
    val reading = Box(Reading(18))
    val snapshot = reading.value

    val label = Box(Label("传感器 A"))
    showLabel(label.value)
    showLabel(label.value)
    println("reading ${snapshot.amount}")
}
```

## parse-duration

用 `?` 从 `parseLong` 的 `Result<Long, ParseError>` 取出成功值，再构造本函数的 `Ok(String)`。
失败时，`?` 将原来的 `ParseError` 转移到 `Result<String, ParseError>` 的 `Err` 并提前返回。
调用者可用其中的偏移报告出错字节。
[Guide 09 的 Result 传播规则](../guide/09-nullability-errors.md#resultt-e-与-postfix-)

```koven parse-duration
import koven.text.ParseError
import koven.text.parseLong

fun describeDuration(text: String): Result<String, ParseError> {
    val duration = parseLong(text)?
    return Ok("${duration} ms")
}

fun reportDuration(text: String): Unit {
    val result = describeDuration(text)
    when (result) {
        is Ok -> println(result.success)
        is Err -> {
            val cause = result.error
            when (cause) {
                is ParseError.InvalidDigit -> println("invalid digit at byte ${cause.offset}")
                ParseError.MissingDigits -> println("missing digits")
                ParseError.OutOfRange -> println("out of range")
            }
        }
    }
}

fun main(): Unit {
    reportDuration("125")
    reportDuration("12x")
}
```

输入 `125` 输出 `125 ms`，输入 `12x` 报告字节偏移为 2。偏移从 0 开始。

## collections-and-borrow-results

以下说明帮助选择已有能力；不会把任意组合或未列出的标准库 API 当作可用。
本页具名 fence 是示例源码，已登记的输出合同保存在 `examples.json`。

### List 和 Map 从哪里开始

- 顺序迭代先看 [iteration](#iteration) 的 Array 和 [unit-loop-cleanup](#unit-loop-cleanup) 的
  MutableList。List 可用 `val items = listOf(1, 2, 3)` 初始化，再用 `for (item in items)` 顺序借用元素；
  [已有 List 源码](../../crates/lang-codegen/src/native_sequential_for_tests.rs)展示构造后传给 Borrow 参数并迭代。
  具名 owner、Borrow 参数和临时来源有 native 支持；字段和 Inout 参数作为迭代来源仍明确拒绝。
  具体来源与退出限制见[顺序迭代边界](../architecture/finite-sequential-iteration.md)。
- [argv-word-frequency](#argv-word-frequency) 是可运行的 Map 应用：`mutableMapOf<String, Int>()`
  建表，`get` 得到可空计数，`put` 更新，`remove` 移出计数。两次 `for` 都遍历 argv，
  第二遍只在首次成功删除时输出，因此保持首次出现顺序，不依赖 Map 的内部顺序。
- 借用已有槽位另有 `requireValue` 与同步 `withValue`；前者缺失时 abort，后者在命中时调用
  Borrow callback。它们的值类型和清理边界见[Map 访问说明](../architecture/map-native-execution.md)，
  不能把返回借用当成取出一个 owned 值。
- Map 的 `for ((key, value) in source)` 已有有限 single/unit 后端 native 子集：两个具名分量
  共享借用，沿插入链遍历。[具名参数源码](../../crates/lang-codegen/tests/fixtures/map-provider-0331/map.ko)、
  [temporary 源码](../../crates/lang-codegen/tests/fixtures/map-provider-temporary-0331/map-temporary.ko)与
  [local 后用源码](../../crates/lang-codegen/tests/fixtures/map-provider-local-sources-0331/local-later-use.ko)
  展示不同来源；另有有界[Borrow 直接退出](../../crates/lang-codegen/tests/fixtures/map-provider-borrow-exits-0331/map-borrow-break.ko)
  与[Resource 分量正常耗尽](../../crates/lang-codegen/tests/fixtures/map-provider-resource-0331/map-resource.ko)回归源码。
  具体 kind/access、退出和嵌套范围见[Map 支持矩阵](../architecture/map-borrowed-iteration.md)。
  这些是后端回归来源，尚未新增本页公开 CLI 合同；Field/Inout 原生按 Guide 延后。
  已验组合还包括 own MutableMap、透明 Group、既有 Resource/nullable payload、Pure 后用与重复遍历，
  以及实参交付、intrinsic/Unit callable 出生、有限 If/When/外层循环与真实 lambda body。
  local/alias 按实际声明、Move、替换 epoch 运输当前 owner；原后续
  [Map Return](../../crates/lang-codegen/tests/fixtures/map-provider-scope-0331/P19-for.ko)、
  [Move](../../crates/lang-codegen/tests/fixtures/map-provider-scope-0331/P20-for.ko)与
  [put](../../crates/lang-codegen/tests/fixtures/map-provider-scope-0331/P21-for.ko)
  的双入口回归分别核真实交付、successor owner 与更新后的 SSA owner。
  这些有限代表不构成所有 source、payload、条件或返回 ABI 组合的支持；具体调用/ABI 前置见矩阵。
- 导入 `koven.algorithms.*` 后，对 `listOf(1, 2, 3)` 的结果 `xs` 调用
  `xs.drop(1).map { it * 2 }`，新列表依次保存 `4` 和 `6`。空视图不调用回调。
  如需统计调用次数，先声明 `var calls = 0`，再执行
  `val ys = xs.drop(1).map { x -> calls = calls + 1; x * 2 }`。
  返回后 `calls` 是 2，可以继续读写。见[双入口测试](../../crates/lang-cli/tests/native_cli/collection_algorithms.rs)和[数组、可变列表的限制](known-limitations.md)。
  词频里的 `decimal` 是本页实现的普通函数。

### 普通返回与借用返回不同

[function](#function) 的 `greeting(): String` 返回由调用方接收的普通值；
[borrowing](#borrowing) 则只在函数调用期间借用参数，不取走 owner。
若函数要把现有对象的借用交给调用方，声明中须明确结果和唯一来源，例如
`fun view(source: String): borrow String from source = source`。
调用方可用 `borrow val item = view(source)` 保留借用；结果不是独立 owner，来源必须存活，
借用结束前不能移动或冲突修改来源。直线序列的已证明最后使用可结束借用，不能由读者任意猜测。
已有[多参数来源示例](../../crates/lang-codegen/tests/fixtures/multi_borrow/first_parameter.ko)
展示保留结果后继续使用，以及借用结束后再交付来源。

在支持的直接具名同步调用中，也可写 `observe(view(source))`，不必先建局部借用绑定；
见[已有源码](../../crates/lang-codegen/tests/fixtures/nested_borrow/single_direct.ko)与
[同步实参边界](../architecture/synchronous-borrow-result-arguments.md)。这些后端回归源码不等于
本页新增的 CLI 合同；普通借用返回仍限已接通的表达式体、具名包装及具体泛型实例，
不提供可存储引用、任意条件来源、Inout 来源、闭包逃逸或一般跨控制流借用。

普通 Borrow 的非泛型 value-class 方法已能返回 owned Int/Boolean；
[Boolean 字段示例](../../crates/lang-codegen/tests/fixtures/readonly_methods/bool.ko)在公开单文件
CLI 测试中使用 `--entry entry` build/run。此能力不表示单文件入口的普通 class 方法、
任意 receiver 来源或借用返回方法已全部支持。

### List/View 范围与正常短路

单文件和 project CLI 都从标准库加载范围算法。下面显式导入 `take`，把具名 List 的前两个元素借给
`available`，再逐项输出 `amber` 和 `blue`。使用 `drop` 或 `dropLast` 时分别导入对应名称。
[Guide 02 的标准库加载规则](../guide/02-names-files-packages.md#标准环境与允许加载的标准库源)

```koven range-take
import koven.algorithms.take

fun main(): Unit {
    val colors = listOf("amber", "blue", "copper")
    borrow val available = take(colors, 2)
    for (color in available) {
        println(color)
    }
}
```

可直接运行 `kovenc run source.ko`。项目模式使用 [cross-file](#cross-file) 的目录布局，在同一源码
前加一行 `package app`，再执行 `kovenc run --project project.toml --entry app.main`。

`take` 在非负数量超过长度时截到边界，负数会触发 abort。View 借用原集合中的元素，读取期间来源必须存活。
[Guide 12 的 View 规则](../guide/12-collections-destructuring.md)

已建立的同根范围可在受限词法块里比较 Int、执行语句 `if`，并使用单层 Boolean `&&`/`||`：
该块的范围绑定须全部在前，短路仅作为直接 Boolean 局部初始化、直接同步调用的 Boolean
实参，或已支持语句 `if` 的完整条件。左侧执行一次，右侧只在选中时执行；合流后可继续读取范围。
这里的调用必须满足只读交付限制，不允许 owning MoveOnly 实参/receiver 或 Inout/mutating 调用。
嵌套短路、循环体内短路、多 root、新分支绑定、nullable/索引等复杂操作仍不属于这个子集。
真实公开 project 来源见[范围短路测试](../../crates/lang-cli/tests/range_project_cli/boolean_short_circuit.rs)，
完整限制见[范围局部控制流](../architecture/range-local-control-flow.md)。

Map 的返回表达式也有窄范围支持：[已有回归源码](../../crates/lang-codegen/tests/fixtures/map-return-last-use-0318/cardinality.ko)
验证单一局部 Map<Int, String> 配合临时 Array<Int> 顺序循环，在 Int return 操作数中
`remove`/`contains` 后正常返回并清理。
这是 single/unit 后端 native 的代表源码，不是 Map 遍历，也不是本页新增的公开 CLI 合同；
不能外推所有容器、嵌套循环或任意返回表达式。具体范围见[Map owner 与循环](../architecture/map-loop-owner-carry.md)。

Map 双分量借用遍历已有 single/unit 后端的有限嵌套回归：同根与不同 root、own Resource、
temporary/nullable payload，以及三层遍历的内层 break 和全层 return 清理。
来源、类型与退出组合见[当前矩阵](../architecture/map-borrowed-iteration.md)；Field/Inout 和
String? ABI 边界仍保留，这些后端回归不增加本页公开 CLI 的可执行合同。

## root-replace-swap

这里只对完整 `var` root 做原地置换，不推导字段或容器 element place 的支持范围。

```koven root-replace-swap
fun main(): Unit {
    var left = 1
    var right = 2
    val old = replace(&left, 3)
    swap(&left, &right)
    if (old == 1 && left == 2 && right == 3) { println("root swap") }
}
```

## deinit

concrete resource class 在作用域退出时析构；deinit 借用读取仍存活的字段。

```koven deinit
class Resource(val name: String) { deinit() { println(this.name) } }
fun main(): Unit { val resource = Resource("drop"); println("body") }
```

## cross-file

将两个 fence 分别保存为 `src/app/Main.ko` 和 `src/app/Values.ko`。
project manifest `project.toml` 内容如下：

```toml
schema = "koven.project"
version = 1

[project]
language-version = "1"
name = "tutorial"
source-roots = ["src"]
```

`language-version = "1"` 声明项目针对的语言版本；省略时按 `"1"` 处理，`check`/`build`/`run`
会在 stderr 给出一行提示。
使用 `kovenc build --project project.toml --entry app.start -o program`，
或 `kovenc run --project project.toml --entry app.start`。
本例集中展示跨文件普通函数调用；跨文件顺序迭代及退出另见 [unit-loop-cleanup](#unit-loop-cleanup)。

```koven cross-file
package app
fun start(): Unit { println(message()) }
```

```koven cross-file-values
package app
fun message(): String = "cross file"
```

## parameter-report

三个文件共同使用上一节的 `project.toml`，entry为 `app.main`：
`kovenc build --project project.toml --entry app.main -o program`，
`kovenc run --project project.toml --entry app.main -- alpha 你好 tail`。
本例四组argv已由SPEC-0268在双宿主通过真实build、artifact与run验收。

`src/app/model.ko`：

```koven parameter-report-model
package app

class Report(var text: String)
```

`src/app/processor.ko`：

```koven parameter-report-processor
package app

fun reportArguments(args: Array<String>): Unit {
    val report = Report("start")
    for (argument in args) {
        val previous = replace(&report.text, argument.clone())
        println(report.text)
    }
    println("processed")
}
```

`src/app/main.ko`：

```koven parameter-report
package app

fun main(args: Array<String>): Unit {
    reportArguments(args)
    println("done")
}
```

跨文件 `Report` 的字段通过 `replace` 更新，`previous`接收并清理旧owner；
`println(report.text)`直接借用字段。循环binding借用argv元素，显式clone生成独立字段owner。
同一源码验证空argv、`alpha`、`alpha 你好 tail`及一个空字符串参数；每组均build、执行产物、run。
`processed`与`done`保证循环后代码和caller均继续执行。完整输出见 `examples.json`。

## numbers-bitwise

本例使用固定 Int，验证不同 radix 和分隔符表示同一数值，以及32位移位计数屏蔽。
语义以 [表达式与运算符](../guide/04-expressions-operators.md)为准；没有演示全部整数宽度或溢出情况。

```koven numbers-bitwise
fun main(): Unit {
    val decimal = 42
    val hexadecimal = 0x2A
    val binary = 0b10_1010
    if (decimal == hexadecimal && hexadecimal == binary && 1_024 == 1024) {
        println("literals")
    }
    if ((1 shl 33) == 2 && (binary and 0b1111) == 10) {
        println("bits")
    }
}
```

## scope-cleanup

资源保留到对应函数作用域退出；callee 的第二个资源先析构，随后是第一个资源，再继续 caller 语句。
最后 caller 的资源析构。这里观察的是 resource 规则，不据此推定纯内存值的 ASAP 清理时机。

```koven scope-cleanup
class Resource(val name: String) { deinit() { println(this.name) } }
fun inner(): Unit {
    val first = Resource("first")
    val second = Resource("second")
    println("inner")
}
fun main(): Unit {
    val outer = Resource("outer")
    inner()
    println("after")
}
```

## unit-loop-cleanup

两个文件使用前述 `project.toml`，entry 为 `app.main`。
本例组合已支持的 unit native for、临时 MutableList provider、借用调用、局部资源及三条退出路径。
mode 0 走 continue，两次访问；mode 1 在第一次访问后 break；mode 2 在第一次访问后 return。
每轮局部资源均先清理；容器元素随后按逆序清理。return 跳过 `after`，但外层资源与 caller 仍有可见输出。
不推导 Map、任意 provider 或全部嵌套控制流支持范围。

`src/worker/Work.ko`：

```koven unit-loop-cleanup-worker
package worker

class Leaf(val name: String) { deinit() { println(this.name) } }
fun inspect(leaf: Leaf): Unit { println("visit") }
fun work(mode: Int): Unit {
    val outer = Leaf("outer")
    for (item in mutableListOf(Leaf("first"), Leaf("second"))) {
        val local = Leaf("local")
        inspect(item)
        if (mode == 2) { return }
        if (mode == 1) { break }
        continue
    }
    println("after")
}
```

`src/app/Main.ko`：

```koven unit-loop-cleanup
package app

fun main(): Unit {
    println("continue")
    worker.work(0)
    println("break")
    worker.work(1)
    println("return")
    worker.work(2)
    println("caller")
}
```

## text-records

用 `lines()` 把 UTF-8 文本拆成行，再用 `split("=")` 拆出键和值。示例同时接收 CRLF、LF 和没有
行终止符的最后一行。`split` 保留空字段，因此 `voltage=` 会交给 `parseLong` 报缺少数字，
而 `comment` 会在检查字段数量时失败。`12x` 的偏移 `2` 从值字段起始字节算起。

```koven text-records
import koven.text.ParseError
import koven.text.lines
import koven.text.parseLong
import koven.text.split

fun showRecord(line: String): Unit {
    val fields = line.split("=")
    when (fields) {
        is Ok -> {
            if (fields.success.size != 2) {
                println("expected key=value")
                return
            }
            val reading = parseLong(fields.success[1])
            when (reading) {
                is Ok -> {
                    println(fields.success[0])
                    println("value = ${reading.success}")
                }
                is Err -> {
                    val cause = reading.error
                    when (cause) {
                        is ParseError.InvalidDigit -> println("invalid digit at byte ${cause.offset}")
                        ParseError.MissingDigits -> println("missing digits")
                        ParseError.OutOfRange -> println("out of range")
                    }
                }
            }
        }
        is Err -> println("invalid separator")
    }
}

fun main(): Unit {
    val rows = "温度=25\r\npressure=12x\nvoltage=\npower=9223372036854775808\ncomment".lines()
    for (row in rows) { showRecord(row) }
}
```

## numbers-and-text

整数字面量会随另一侧的类型定型，所以下面的 `big + 1` 仍是 `Long`。
`toIntOrNull()` 把可表示的浮点数向零截断，`-2.9` 得到 `-2`。
`55296` 位于 Unicode 代理区，`toCharOrNull()` 返回 null，`?:` 才选用替代字符 `'?'`。

`indexOfBytes` 返回 UTF-8 **字节**偏移。`温度` 占 6 字节，等号的偏移是 6，
可直接用于 `sliceBytes`。`parseInt` 与 `parseLong` 共享词法与错误分类。

`reading` 先取指定下标的读数，越界时再取第一项。如果列表为空，就采用默认值 `-1`。
最后一行输出 `21 0 -1`，其中的 `0` 是第一项的有效读数，不会触发下一次回退。

```koven numbers-and-text
import koven.math.sqrt
import koven.text.byteLength
import koven.text.indexOfBytes
import koven.text.parseInt
import koven.text.sliceBytes
import koven.text.startsWith

fun reading(samples: List<Int>, i: Int): Int =
    samples.getOrNull(i) ?: samples.getOrNull(0) ?: -1

fun doubled(line: String): Unit {
    val at = line.indexOfBytes("=")
    if (at == -1) {
        println("no separator")
        return
    }
    val value = line.sliceBytes(at + 1, line.byteLength())
    when (value) {
        is Ok -> {
            val parsed = parseInt(value.success)
            when (parsed) {
                is Ok -> println("${parsed.success * 2}")
                is Err -> println("not an Int")
            }
        }
        is Err -> println("bad range")
    }
}

fun main(): Unit {
    val big: Long = 4000000000L
    println("${big + 1}")
    val side = 3.0
    println("${sqrt(side * side + 16.0)}")
    println("${7.9.toInt()} ${'K'.code} ${Char(97)}")
    println("${(-2.9).toIntOrNull() ?: 0} ${55296.toCharOrNull() ?: '?'}")
    val line = "温度=21"
    if (line.startsWith("温度")) { println("${line.indexOfBytes("=")}") }
    doubled(line)
    doubled("压力=12x")
    doubled("comment")
    val samples = listOf(0, 21)
    println("${reading(samples, 1)} ${reading(samples, 5)} ${reading(listOf<Int>(), 0)}")
}
```

## equatable-bound

`<T : Equatable>` 允许泛型函数对 `T` 使用 `==`。整数和 `String` 满足这个上界。
一个 `value class` 只有在[每个字段都满足上界](../guide/03-types-generics.md#值语义能力)时才满足它。
传入普通 `class` 会报 L0161。未加上界的 `T` 也不能直接用 `==` 比较。

下面的 `Sample` 按 `Double` 字段比较。正零和负零相等，NaN 与自身比较仍为假，
所以第二行输出 `true false`。枚举先比较变体，再比较该变体的载荷。
`Measured` 把读数装进 `Sample`，`Estimated` 直接携带 `Double`，两者都遵循相同的浮点比较规则。
即使实测值和估计值都是零，`Measured` 和 `Estimated` 也不相等。两者都与缺测的 `Missing` 不同。

```koven equatable-bound
fun <T : Equatable> same(left: T, right: T): Boolean = left == right

fun <T : Equatable> countOf(target: T, values: List<T>): Int {
    var count = 0
    for (value in values) {
        if (value == target) { count = count + 1 }
    }
    return count
}

value class Point(val x: Int, val y: Int)
value class Sample(val reading: Double)
enum class Reading { Measured(value: Sample), Estimated(value: Double), Missing }

fun main(): Unit {
    println("${same(1, 1)} ${same("a", "b")} ${same(Point(1, 2), Point(1, 2))}")
    val nan = 0.0 / 0.0
    println("${same(Sample(-0.0), Sample(0.0))} ${same(Sample(nan), Sample(nan))}")
    println("${countOf("ok", listOf("ok", "fail", "ok"))}")
    println("${countOf(Point(0, 0), listOf(Point(0, 0), Point(1, 0)))}")
    val zero = Reading.Measured(Sample(0.0))
    val minusZero = Reading.Measured(Sample(-0.0))
    println("${same(zero, minusZero)} ${same(zero, Reading.Missing)}")
    val estimate = Reading.Estimated(0.0)
    val unknown = Reading.Estimated(nan)
    println("${same(estimate, Reading.Estimated(-0.0))} ${same(unknown, unknown)} ${same(zero, estimate)}")
}
```

## safe-call

`p?.x` 在 receiver 为 null 时整体得 null，不为 null 时读取字段；结果类型为可空，常与 Elvis
`?:` 一起给出缺省值。当前 native 覆盖读取 `Copyable` 存储字段（Guide 09；MoveOnly 字段报 L0175）。

```koven safe-call
class Point(val x: Int, val y: Int)

fun describe(p: Point?): String {
    val x = p?.x ?: -1
    return "x=${x}"
}

fun main(): Unit {
    val some: Point? = Point(3, 4)
    println(describe(some))
    println(describe(null))
}
```

## file-io

`koven.io.File` 的便利读写返回 `Result`，失败时 `IoError` 携带种类、操作名与原路径（Guide 13）。
`readText` 的第二个参数是字节上限，超出时报 `LimitExceeded` 而不是截断。相对路径相对于进程当前目录。

```koven file-io
import koven.io.File
import koven.io.IoError
import koven.io.IoErrorKind

fun save(path: String, text: String): String {
    val result = File.writeText(path, text)
    return when (result) {
        is Ok -> "saved"
        is Err -> "save failed"
    }
}

fun reason(error: IoError): String {
    if (error.kind == IoErrorKind.NotFound) { return "not found" }
    return "read failed"
}

fun load(path: String): String {
    val result = File.readText(path, 64)
    return when (result) {
        is Ok -> "read: " + result.success
        is Err -> reason(result.error)
    }
}

fun main(): Unit {
    println(save("note.txt", "hello file"))
    println(load("note.txt"))
    println(load("missing.txt"))
}
```

## thread-channel

受限线程与 channel 位于 `koven.concurrent`，须显式 import（Guide 13）。`thread(move { })`
把捕获的发送端所有权移入线程；`join()` 取回线程结果。`receive()` 返回可空值，全部发送端
释放且队列为空时得 null。`Thread` 是资源类型，未显式 `join()` 时在作用域末尾隐式 join。

```koven thread-channel
import koven.concurrent.*

fun main(): Unit {
    val (sender, receiver) = channel<String>()
    val worker: Thread<Int> = thread(move {
        sender.send("one")
        sender.send("two")
        return 2
    })
    val sent = worker.join()
    var i = 0
    while (i < sent) {
        val item = receiver.receive()
        if (item != null) { println(item) }
        i = i + 1
    }
    println("sent ${sent}")
    val rest = receiver.receive()
    if (rest == null) { println("closed") }
}
```

## parse-setting

`parseSetting` 对外返回 `Result<Long, SettingError>`。解析失败时，`when` 将原始
`ParseError` 存入 `SettingError.InvalidValue`，并附上配置行号。合法数字也可能违反配置规则，
例如零会产生 `SettingError.NonPositive`。调用者可以先匹配配置错误，再检查解析原因。

```koven parse-setting
import koven.text.ParseError
import koven.text.parseLong

enum class SettingError {
    InvalidValue(line: Int, cause: ParseError),
    NonPositive(line: Int)
}

fun parseSetting(line: Int, text: String): Result<Long, SettingError> {
    val parsed = parseLong(text)
    return when (parsed) {
        is Ok -> {
            val value = parsed.success
            if (value > 0L) Ok(value) else Err(SettingError.NonPositive(line))
        }
        is Err -> Err(SettingError.InvalidValue(line, parsed.error))
    }
}

fun showSetting(line: Int, text: String): Unit {
    val result = parseSetting(line, text)
    when (result) {
        is Ok -> println("setting: ${result.success}")
        is Err -> {
            val failure = result.error
            when (failure) {
                is SettingError.InvalidValue -> {
                    val cause = failure.cause
                    when (cause) {
                        is ParseError.InvalidDigit -> println("line ${failure.line}: invalid digit at byte ${cause.offset}")
                        ParseError.MissingDigits -> println("line ${failure.line}: missing digits")
                        ParseError.OutOfRange -> println("line ${failure.line}: out of range")
                    }
                }
                is SettingError.NonPositive -> println("line ${failure.line}: expected a positive value")
            }
        }
    }
}

fun main(): Unit {
    showSetting(1, "125")
    showSetting(2, "12x")
    showSetting(3, "")
    showSetting(4, "9223372036854775808")
    showSetting(5, "0")
}
```

`125` 返回成功。`12x` 保留非法字节的零基偏移 `2`，空输入和超出 Long 上限分别保留原解析错误。
`0` 可以解析为数字，在正数检查中失败。

## reject-discarded-result

`parseLong` 返回 `Result<Long, ParseError>`。单独写成一条语句时，编译器报 `L0171`。
可以用 `when` 处理两种分支，或按 Guide 的错误传播规则在返回 `Result` 的函数中使用 `?`。
有意忽略时可将结果绑定到局部 `val`。

```koven reject-discarded-result
import koven.text.parseLong

fun main(): Unit {
    parseLong("42")
}
```

## reject-immutable-place

`replace` 需要可变 place；`val` root 不满足要求。JSON 合同固定完整诊断和 Span。

```koven reject-immutable-place
fun main(): Unit {
    val number = 1
    val previous = replace(&number, 2)
}
```

## reject-iteration-move

循环从 provider 借用元素期间，不能把 provider owner 移交给 own 参数。
这与下面普通 use-after-move 负例不同：拒绝的是活跃迭代借用期间的移动。

```koven reject-iteration-move
class Item()
fun consume(own items: Array<Item>): Unit {}
fun main(): Unit {
    val items = arrayOf(Item())
    for (item in items) {
        consume(items)
    }
}
```

## reject-typed

```koven reject-typed
fun types(): Unit { val item: String = 1
val second: Boolean = 2 }
class Resource()
fun take(own resource: Resource): Unit {}
fun moves(own resource: Resource): Unit {
    val first = take(resource)
    val second = take(resource)
}
fun main(): Unit {}
fun invalid(): Int = 1
```

## reject-ownership

```koven reject-ownership
class Resource()
fun take(own resource: Resource): Unit {}
fun moves(own resource: Resource): Unit {
    val first = take(resource)
    val second = take(resource)
    val third = take(resource)
}
fun main(): Unit {}
fun invalid(): Int = 1
```

## gap-scope-branch

本例的原始 `InvalidSsa` 失败保存在 SPEC-0271 的历史证据中。
SPEC-0273 补齐控制体正常出口的资源清理后，同一源码加入实际 CLI 合同；
输出依次为 `inner`、`second`、`first`、`after`、`outer`，证明分支内逆序清理及外层资源存活。

```koven gap-scope-branch
class Resource(val name: String) { deinit() { println(this.name) } }
fun main(): Unit {
    val outer = Resource("outer")
    if (true) {
        val first = Resource("first")
        val second = Resource("second")
        println("inner")
    }
    println("after")
}
```

## argv-word-frequency

三个文件沿用 `source-roots = ["src"]` 的 project，entry 为 `app.main`。
每个参数是一个完整词；按首次出现次序原样输出词、TAB、计数、LF。
空参数也是词；词内的控制字符原样保留，输出不是可逆的行格式。

`src/app/decimal.ko`：

```koven argv-word-frequency-decimal
package app

fun decimal(value: Int): String {
    if (value < 0) { error("negative count") }
    val digit = when {
        value % 10 == 0 -> "0"
        value % 10 == 1 -> "1"
        value % 10 == 2 -> "2"
        value % 10 == 3 -> "3"
        value % 10 == 4 -> "4"
        value % 10 == 5 -> "5"
        value % 10 == 6 -> "6"
        value % 10 == 7 -> "7"
        value % 10 == 8 -> "8"
        else -> "9"
    }
    val prefix = if (value >= 10) { decimal(value / 10) } else { "" }
    return prefix + digit
}
```

`src/app/statistics.ko`：

```koven argv-word-frequency-statistics
package app

fun printWord(word: String, count: Int): Unit {
    println(word + "\t" + decimal(count))
}
```

`src/app/main.ko`：

```koven argv-word-frequency
package app

fun main(args: Array<String>): Unit {
    var counts = mutableMapOf<String, Int>()
    for (word in args) {
        val previous = counts.get(word)
        val count = if (previous == null) { 1 } else { previous + 1 }
        counts.put(word.clone(), count)
    }
    for (word in args) {
        val count = counts.remove(word)
        if (count != null) {
            printWord(word, count)
        }
    }
}
```

统计借用 argv 两遍，共 O(n) 次 Map 操作；String clone、字节哈希/相等与碰撞成本另计，
不据此承诺总时间 O(n)。第一遍 clone 每个词为 Map 提供独立 owned key；第二遍按 argv
顺序 remove，仅首次移出计数时输出，不依赖 Map 遍历顺序。`count` 不超过 `args.size`，
保持在非负 Int 域。decimal 最多递归十层，支持 0 到 Int.MAX_VALUE；负值在正常输出之前
abort。该应用只组合现有 Map、String clone 和 nullable 合同，没有新增集合或格式化 API。
