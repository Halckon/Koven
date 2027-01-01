---
domd-id: 996bbebe-6588-495d-b4ac-e9dc89c90f61
---

# v1 未定义表面的统一提案

> **性质**：非规范候选设计 · **状态**：已裁定（2026-12-14，见 §9）；首批 Q-A1/A5、Q-B1–B3 已由 Guide v0.89 启用，其余未启用 · **读取时机**：为 N09、L6、L6b、S2、S3、S6、S7、L16 起草 Guide 增量或 Spec 时；评审 v1 剩余表面的启用批次时 · **唯一真源**：本页维护各项候选条文、取舍与“用户裁定清单”；现行语义以 [Guide v0.81](../guide/README.md) 为准，范围与状态以 [Roadmap](../roadmap/README.md) 为准

本文不修改或启用任何 Guide 规则，不批准 Spec/ADR，不授权实现。基线：`main` e19115117，
Guide v0.81，`docs/roadmap/v1.json` 同一提交。示例代码只表达拟议条文，不是现行合法源码。

## 1. 读法与组织原则

- **内核优先**：每项先拆成“语言基底 / 语法糖 / 库”三层。基底指必须进编译器的能力，
  糖指可在基底上改写的写法，库指可信标准源 `.ko` 中的声明。方案按基底路线组织（§3），
  库表面挂在它依赖的基底之下（§4），启用顺序另见 §6。
- **命名靠拢 Kotlin**：每个公开名字先列 Kotlin 对应物；偏离处写明理由。
- **兼容约束**：凡涉及 [v1 冻结约束](v1-freeze-decisions.md) Z2、Z5、Z7、Z11 的条目，本页给出
  逐条核对结论；v1 发布后公开名字只能增加，所以“先少给、以后纯增量补齐”优先于“先给一个以后要改的形状”。
- **E2/E3 边界**：凡依赖借用、资源或闭包的新所有权规则，本页只写依赖关系与可观察合同，
  不设计细化层或内核实现。
- 不涉及 v2 动态分发与 `Shareable`、v3 协程；不把 Kotlin 或 Rust 的默认语义直接搬入。

## 2. 总览

| 节    | 项                                | 路线图            | 现状                                     | 主要层         | 依赖 E3                   | 规模           | 建议批次            |
| ---- | -------------------------------- | -------------- | -------------------------------------- | ----------- | ----------------------- | ------------ | --------------- |
| §3.1 | 可信扩展声明的统一基底                      | L6b、S3、L16 的前置 | 只开放 String 与 N1a List/View 的 Borrow 扩展 | 基底          | 否（`inout` 扩展的 native 是） | M            | A（`inout` 部分 B） |
| §3.2 | lambda 返回值参与泛型推导                 | S2             | 只有无参 lambda                            | 基底          | 否                       | M            | A               |
| §3.3 | 泛型类 `borrow T from this`         | N09            | 条文已覆盖，实现报 L0164                        | 实现          | 是                       | S（条文）/ M（实现） | 澄清即可            |
| §3.4 | 只读 `borrow var` 游标               | S7             | Guide 10 禁止                            | 基底          | 是                       | L            | C               |
| §3.5 | `exitProcess`                    | L6 / D9        | “另行定义”                                 | 基底（小）+ 库    | 否                       | S            | A               |
| §3.6 | 显式流 owner 与 close                | L6 / Z5        | “后继合同”                                 | 库（复用资源凭据基底） | 部分                      | M            | B               |
| §4.1 | `koven.time` 与 `koven.math` 扩展成员 | L6b / Z2       | math 已启用；time 未定义                      | 库           | 否                       | M            | A               |
| §4.2 | owned 集合算法                       | S3 / Z7        | 未定义                                    | 库           | `inout` 部分是             | M            | A + B           |
| §4.3 | forEach 与 List/Map 高层基础 API      | L16 / Z7       | 未定义                                    | 库           | 借用返回部分是                 | M            | A（借用返回 C）       |
| §4.4 | 非空 `mapOf`                       | S6             | “后继合同”                                 | 预声明构造       | 否                       | S            | A               |
| §5   | 扫描补遗                             | L5、L11、L3b     | 见该节                                    | —           | —                       | —            | —               |

规模：S 约一个 Spec；M 两到三个 Spec；L 依赖内核原型验收后再起多个 Spec。

---

## 3. 基底路线

### 3.1 可信扩展声明的统一基底（L6b、S3、L16 共同前置）

**现状**
- [Guide 05 声明语法](../guide/05-declarations-callables.md#声明语法)：显式 receiver 只用于
  [N1a 范围 carrier](../guide/12-collections-destructuring.md#算法与声明边界)与
  [Guide 13 已发布的 String Borrow 扩展](../guide/13-program-runtime-standard-library.md#文本字节与严格解析)；
  `receiver_mode` 只允许 `borrow`，`inout` 扩展报 L0076，`own` 扩展报 L0164。
- [Guide 12 §算法与声明边界](../guide/12-collections-destructuring.md#算法与声明边界)：N1a 扩展只交付
  carrier，并明确“不开放用户扩展、任意 receiver、扩展属性、mode 重载或 inout 扩展”。
- [Guide 15](../guide/15-conformance-and-staging.md) 第 9 行：自定义属性访问器“在本语言 v1 中不支持”，
  “属性访问始终直接对应存储字段”。
- [Guide 13 koven.math](../guide/13-program-runtime-standard-library.md#基础数学-kovenmath)：`pow`、
  `absoluteValue`、`sign` 等“随标量 receiver 的扩展声明另行启用”。
- 路线图 S3 note：contains/indexOf 需要“新的可信 List/View 普通值扩展机制”。
- 用户已裁定：Duration 以开放扩展属性对齐 Kotlin（[v0.56 启用账本](../archive/migrations/v0.56-enablement.md)）。

**问题**：现有两处扩展各自是一张封闭白名单（String 返回 owned 值；List/View 返回 carrier）。
L6b 需要标量 receiver 与扩展属性，S3/L16 需要 List/View/Array/MutableList receiver 返回普通值，
原地算法还需要 `inout` receiver。若每次再开一张白名单，就是按算法名逐个加 intrinsic，违背
[collection r3 §8.1](collection-algorithm-ownership-r3.md#81-实现载体依赖受限扩展函数)。

**推荐方案**：把“可信扩展声明”定为一项基底能力，按三个维度给出封闭集合，取代两张白名单。

| 维度            | v1 集合                                                                                           |
| ------------- | ----------------------------------------------------------------------------------------------- |
| 声明来源          | 只限可信标准源（沿用现行可信身份判定；package、源码名或路径不能冒充）                                                          |
| receiver 类型   | 八种整数、`Float`、`Double`、`Char`、`Boolean`、`String`、`Array<T>`、`List<T>`、`MutableList<T>`、`View<T>` |
| receiver mode | `borrow`（全部）；`inout`（只限 `Array<T>`、`MutableList<T>`，批次 B）                                       |
| 结果            | owned 普通值；N1a carrier `from this`（现行）；`borrow U from this`（批次 C）                                |
| 成员种类          | 扩展函数；只读计算扩展属性                                                                                   |

```kotlin
// 可信标准源中的声明（用户源码不能写）
package koven.math
fun Double.pow(x: Double): Double = ...
val Int.absoluteValue: Int get() = if (this < 0) -this else this

package koven.algorithms
fun <T : Equatable> List<T>.contains(element: T): Boolean { ... }
inout fun <T> MutableList<T>.reverse(): Unit { ... }      // 批次 B
```

- **查找规则**：成员优先于扩展（同 Kotlin）；扩展只在显式 import 其 package 后可见；
  同名扩展按 receiver 的规范化类型精确选择，不做隐式转换或 receiver 子类型匹配；
  两个可见扩展对同一 receiver 同名同参时报既有重载歧义（L0124）。
- **扩展属性**：写法照 Kotlin `val R.name: T get() = expr`，只读、无 backing field、每次读取
  求值一次 getter，receiver 以 Borrow 交付。`get()` 只在可信标准源中解析；用户源码中的
  `get()` 访问器与扩展属性声明仍被拒绝。Guide 15 第 9 行改为“用户源码不支持自定义访问器”。
- **标量字面量 receiver**：`5.seconds`、`1.5.seconds` 词法上已无歧义（`1.` 不是浮点 token，
  见 [Guide 01](../guide/01-lexical.md)），属于普通 postfix 成员访问。
- 本项新增 `val R.name ... get()` 声明语法，属于[表面语法提案增量门禁](README.md#表面语法提案增量门禁仅限新增或修改表面语法)
  的范围，进入 Guide 前须补齐 6 项内容；其余部分只放宽已有语法的语义准入。

**分层**：基底 = 扩展声明的查找、receiver mode 与结果合同；糖 = 扩展属性的无括号读取；
库 = 每个具体扩展成员。

**Kotlin 对应**：Kotlin 扩展函数与扩展属性。偏离：(1) 只限可信标准源声明，用户声明随
[X11](../roadmap/README.md)（v2）；(2) receiver mode 显式；(3) 不支持 nullable receiver
（`fun T?.x()`）与泛型 receiver `fun <T> T.x()`。

**备选**
- (b) 各自白名单（String、N1a、标量、集合各一张）：短期改动小，长期每加一个成员都要改 Guide，
  且与 r3 的“构造原语复用、算法写在 `.ko`”冲突。
- (c) v1 直接向用户开放扩展：把 X11 提前，需要解决用户扩展与成员、跨 package 的遮蔽规则，
  超出 v1。

**依赖**：Phase 1 语法（扩展属性）；Phase 2 查找与能力；`inout` receiver 的 native 交付依赖
E3（[receiver 借用快照](../architecture/receiver-borrows.md)写明 single Inout receiver native
仍是既有边界）。新诊断：建议新增一个码报告“用户源码声明扩展或访问器”，以替代目前分散的
L0076/L0164 拒绝；也可沿用现码，由裁定决定。

**规模**：M。

### 3.2 lambda 返回值参与泛型推导（S2）

**现状**：[Guide 07 §范围与边界](../guide/07-calls-lambdas-closures.md#范围与边界)只读取非 lambda
实参；唯一例外（v0.70）是“只有一个候选”时的无参 lambda。[Guide 03 §Expected Type](../guide/03-types-generics.md#expected-typelocal-与-lambda)
不从带参 lambda 的 body 猜参数类型。路线图 S2 note：“map/fold 的前置”。

**问题**：`list.map { it * 2 }` 中 `T` 可由 receiver 推出，`R` 只能由 lambda 返回值得到；
现行规则下报 L0140。

**推荐方案**：两段式、单向、局部。

1. 第一段：照现行规则，从 receiver 与非 lambda 实参推导类型参数。
2. 第二段：按源码顺序逐个处理 lambda 实参。对应形参的**参数类型**在代入已解出的类型参数后
   必须不含未解变量，否则仍报 L0140；满足时以这些参数类型作为 expected 检查 lambda，
   按 v0.72 的结果 join 规则得到返回类型，再与形参的返回类型做结构匹配，补解剩余类型参数。
   后一个 lambda 可使用前一个 lambda 补解出的结果。
3. 全部类型参数仍须得到唯一解；推出 `Nothing` 的 lambda 不提供推导依据（同 v0.70）。
4. 适用条件：按 receiver、名称、实参数量与非 lambda 实参过滤后**恰剩一个候选**。
   这把 v0.70 的“只有一个候选”放宽为“过滤后只剩一个”，`List<T>.map` 与 `View<T>.map`
   这类按 receiver 区分的同名扩展因此可用。多候选时 lambda body 仍不参与选择。

```kotlin
val doubled = list.map { it * 2 }                  // T = Int（receiver），R = Int（lambda）
val total = list.fold(0L) { acc, x -> acc + x }    // R = Long（initial），lambda 按 R 检查
val names = users.map { it.name.clone() }          // R = String，克隆成本显式
```

**Kotlin 对应**：Kotlin 用完整的局部约束系统，lambda 参数类型也能由返回位置推出。
偏离：不做双向求解，不从 expected 结果类型反推（`val xs: List<Long> = list.map { it }` 中
R 仍由 body 得到 `Int`，再与标注比较）；理由同 Guide 03 现行的确定性阶段边界。

**分层**：全部是基底（Phase 2 类型检查）。

**备选**
- (b) 多候选时在隔离 trial 中各自做两段式：Guide 07 已有 trial 机制，但会让 lambda body
  间接参与候选选择，与现行“overload 候选不因 lambda body 选择”冲突。
- (c) 要求用户写显式类型实参 `list.map<Int, Long> { ... }`：不需要新规则，但与 Kotlin 体验差距大。

**依赖**：无 E3 依赖；不新增诊断码（沿用 L0140、L0084）。**规模**：M（前端推导与 trial 快照）。

### 3.3 泛型类 receiver 的 `borrow T from this`（N09）

**现状**：[Guide 10 §普通借用结果](../guide/10-ownership-borrowing-drop.md#普通借用结果与显式局部绑定)
已允许实例函数写 `: borrow U from this`，并说明“泛型 `T`/`U` 表示被借用对象的类型”。
探针 `conformance/probes/q17_generic_class.ko`：

```kotlin
class Holder<T>(val item: T) { fun get(): borrow T from this = this.item }
fun main(): Unit { val h = Holder("x"); println(h.get()) }
```

当前报 L0164（受限借用路径尚无完整 origin/终止证明），路线图 N09 记为 guide = enabled。

**问题**：条文层面是否还缺什么。核对后只缺一句澄清：泛型类的借用结果在实例替换后按同一规则
检查，来源仍是 receiver，不因 `T` 可能是资源类型或 `MoveOnly` 而改变。未约束 `T` 的析构轨道
已由 [Guide 10 双轨析构](../guide/10-ownership-borrowing-drop.md#双轨析构策略纯内存与资源类型)
定为资源轨道，与借用结果不冲突（借用结果不析构 payload）。

**推荐方案**：不提升 Guide 版本，在 Guide 10 该节补一句纯澄清；N09 作为 E3 后续的实现项，
接受上面的探针。**依赖**：E3（泛型实例的 receiver loan 与结果 loan 延续）。**规模**：条文 S，实现 M。

### 3.4 只读 `borrow var` 游标（S7）

**现状**：[Guide 10](../guide/10-ownership-borrowing-drop.md#普通借用结果与显式局部绑定)：“禁止 `borrow var`”；
[Guide 06 while 流事实](../guide/06-blocks-control-flow.md)：“不启用固定点或 borrow var”。
[之二](evolution-02-route-loan-kernel.md) R2.6 与[之五](evolution-05-data-structure-fitness.md) G4
已于 2026-11-10 决定“随 L2 启用”；[试金石二](data-structure-concurrency-litmus.md#2-试金石二迭代式链表遍历验证-g4--l2-r26)
给出源码与两项独立否定验收。

**问题**：拼写、重绑定的来源规则、循环回边规则、nullable 游标。

**推荐方案**

```kotlin
fun sumList(list: SinglyLinkedList): Long {
    var total = 0L
    borrow var cur: ListNode? = list.head       // 借用 nullable 存储；loan 确定存在
    while (true) {
        if (cur == null) {
            break
        }
        borrow val node = cur                   // 稳定事实收窄为非空
        total = total + node.value.toLong()
        cur = node.next                         // 旧 loan 结束，新 loan 来自同一根
    }
    return total
}
```

1. `borrow var x: U = e` 与 `borrow val` 的初始化规则相同，只是允许 `x = e2` 重绑定。只读：
   不能经 `x` 写入，也没有 exclusive 版本（可写游标归 L4，v1 不做）。
2. **单根**：初始化与每次重绑定的来源必须是同一个根 owner（或同一非 owning 参数/receiver）
   的稳定 place 或其只读投影；不同根报 L0162。根在游标存活期间保持共享冻结（违反报 L0135）。
3. **重绑定**：先求值右侧并建立新 loan，再结束旧 loan；右侧可以读取旧值（`cur = cur.next`）。
   从旧值派生、在重绑定后仍被使用的借用（如 `borrow val old = cur; cur = old.next; use(old)`）
   保持合法，因为它们各自持有同根 loan；但旧值本身在重绑定后不可再通过 `x` 访问。
4. **循环回边**：回边上的来源取并集（R2.6）；由于单根，并集仍是同一根，终止点取循环后最后使用。
5. 绑定槽不可取址或外露（OD1 · A1）；不能作为字段、集合元素、返回值或被 move closure 捕获（L0163）。
6. nullable：沿用“被借用的既有存储可以是 nullable，loan 本身确定存在”；不引入 `(borrow T)?`。

**Kotlin 对应**：Kotlin 写 `var cur: Node? = head`，无所有权标记。偏离：必须写 `borrow`，
否则 `var cur = list.head` 是对 `MoveOnly` 节点的非法移出；这是 Koven 所有权模型的固有代价。

**分层**：全部是基底（Phase 1 语法放开、Phase 3 loan 规则）。

**备选**：拼写 `var cur: borrow ListNode? = ...`（与 R2.1 把 `borrow T` 当类型构造器的方向一致，
但现行 Guide 明确 `borrow` 结果不是 `type_ref` 的一等类型）。推荐 `borrow var`，与 `borrow val` 对称。

**依赖**：E3 与内核原型（回边并集与重绑定的 loan 生命周期须先在[离线内核](offline-kernel-persistent-borrows.md)
验收）；F5 语法门禁（OD4 已明确把 `borrow var` 排除在首轮演练外）。不新增诊断码。**规模**：L。

### 3.5 `exitProcess`（L6，D9）

**现状**：[Guide 13 Conventional main](../guide/13-program-runtime-standard-library.md#conventional-main)：
“`exitProcess` 随 IO 与进程接口另行定义”。D9 已决：`exitProcess(code): Nothing` 随 L6。

**推荐方案**

```kotlin
import koven.system.exitProcess

fun main(args: Array<String>): Unit {
    if (args.size == 0) {
        stderr.write("usage: tool <file>\n")
        exitProcess(2)
    }
}
```

- 声明：`koven.system` 中 `fun exitProcess(status: Int): Nothing`，须显式 import。
- 语义：立即以 `status` 结束整个进程。不运行任何 drop 或 `deinit`，不隐式 join 其他线程，
  不关闭用户资源（由宿主回收描述符）；任何线程中调用都结束整个进程。标准输出在本库无缓冲
  （[Guide 13](../guide/13-program-runtime-standard-library.md#无库缓冲的-stdout)），无须刷新。
- 宿主可见的退出码：任意 `Int`，宿主观察到 `status & 0xFF`（POSIX `_exit` 行为，与 Kotlin/JVM
  在 POSIX 上一致）。`kovenc run` 透传（D9）。
- `kovenc test`：按子进程实际退出码判定（0 为 passed，其余按[测试进程与报告](../guide/13-program-runtime-standard-library.md#测试进程与报告)），
  不额外识别。
- 与 Guide 13“函数返回时，它创建并仍持有的线程都已结束”不冲突：`exitProcess` 不返回；但须在
  线程一节补一句“`exitProcess` 与 abort 一样不执行隐式 join”。

**Kotlin 对应**：`kotlin.system.exitProcess(status: Int): Nothing`，同名、同包结构、同样需要 import。

**分层**：基底 = 一个不展开的进程退出 runtime intrinsic（abort 路径已有同类出口）；库 = 包装函数。

**备选**：(b) 只接受 0–255，越界 abort：更严格，但与 Kotlin 不一致，且 `Nothing` 函数无法返回错误；
(c) 退出前运行当前线程栈上的 drop：需要展开机制，v1 无异常展开，不可行。

**依赖**：无 E3；不新增诊断码。**规模**：S。

### 3.6 显式流 owner 与 close（L6，Z5）

> **进展**：写入一侧 `File.sink`／`FileSink` 已由 Guide v0.106 启用（[SPEC-1593](../archive/specs/1593-file-sink.md)），合同以 Guide 13 为准；读取一侧 `File.source`／`FileSource` 与 `stdin.readBytes` 已由 Guide v0.107 启用（[SPEC-1594](../archive/specs/1594-file-source-and-host-info.md)）；元数据与目录创建已由 Guide v0.108 启用（[SPEC-1595](../archive/specs/1595-io-s3-file-metadata-and-directories.md)）。

**现状**：[Guide 13 §同步 IO 与资源责任](../guide/13-program-runtime-standard-library.md#同步-io-与资源责任)：
“显式流 owner 与 close 仍是后继合同”；[§标准流与便利文件](../guide/13-program-runtime-standard-library.md#标准流与便利文件)
要求后继合同“定义 close 幂等性、drop 的尽力清理及不可观测错误；不从 RAII 推导 close 必成功”。
[网络 owner](../guide/13-program-runtime-standard-library.md#网络-owner-与-kovennet) 已为 `TcpListener`
定义了完整的资源合同：不可伪造的释放凭据、`own close(): Result`、宿主 close 至多一次、
未 close 时尽力关闭并丢弃错误。D9 只涉及退出码，与本项无冲突。

**问题**：v1 是否定义流；若定义，名字、缓冲、close 合同。

**推荐方案**：v1 定义最小的文件流，资源合同完全复用 `TcpListener` 那一套（基底已存在）。

```kotlin
import koven.io.*

fun copyLines(input: String, output: String): Result<Unit, IoError> {
    val source = File.source(input)?
    val sink = File.sink(output, append = false)?
    while (true) {
        val line = source.readLine(maxBytes = 65536)? ?: break
        sink.write(line)?
        sink.write("\n")?
    }
    sink.close()?            // 显式关闭以取得错误；source 在作用域末尽力关闭
    return Ok(Unit)
}
```

| 公开接口                                                                      | 合同                                                                         |
| ------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| `File.source(path: String): Result<FileSource, IoError>`                  | 只读打开；错误分类与[便利文件](../guide/13-program-runtime-standard-library.md#便利文件读写)相同 |
| `File.sink(path: String, append: Boolean): Result<FileSink, IoError>`     | `append = false` 时创建或截断，`true` 时创建或追加；权限同 `writeBytes`                     |
| `FileSource.readLine(maxBytes: Int): Result<String?, IoError>`            | 与 `stdin.readLine` 同合同（EOF、终止符、上限、严格 UTF-8）                                |
| `FileSource.readBytes(maxBytes: Int): Result<Array<UByte>, IoError>`      | 至多读 `maxBytes` 字节；EOF 时为空数组；`maxBytes` 为负返回 InvalidInput                   |
| `FileSink.write(text: String)`、`FileSink.writeBytes(bytes: Array<UByte>)` | 返回 `Result<Unit, IoError>`；write-all，短写续写，EINTR 重试；失败可留下前缀                 |
| `FileSink.flush(): Result<Unit, IoError>`                                 | 无库缓冲，直接成功（同 stdout）                                                        |
| `FileSource.close()`、`FileSink.close()`                                   | `own` 接收者，返回 `Result<Unit, IoError>`；合同同 `TcpListener.close`               |

- 两者是 `MoveOnly` 资源类型：词法作用域析构，用户不能构造、取不到描述符。
- **close 的“幂等性”**：在语言层用“不能二次调用”满足：Ok 与 Err 都消费接收者，再次 close
  在编译期拒绝（L0131），活动借用期间 close 拒绝（L0135）；宿主 close 由释放凭据保证至多一次，
  失败不重试。
- **drop**：未显式 close 时在作用域末尽力关闭，错误丢弃、不 abort、不输出。
- **缓冲**：`FileSink` 无库缓冲，因此“未 close 即丢数据”只可能来自宿主；`FileSource` 内部有
  读缓冲（`readLine` 需要预读），未读部分随 close/drop 丢弃，不可观察。缓冲写入包装留给 IO1。
- 错误的 `operation` 取方法全名（如 `FileSink.write`），`path` 独立持有打开时的路径。

**Kotlin 对应**：kotlinx-io 的 `SystemFileSystem.source(path)` / `sink(path, append)`、
`Source.readLine()`、`Sink.flush()`、`close()`。偏离：(1) 入口挂在已有的 `File` 单例上，不引入
`FileSystem` 与 `Path` 类型（v1 路径是 String）；(2) 读取带显式上限并返回 `Result`（现行 IO 原则）；
(3) 不提供 `use { }`（Z5 非目标，可后加）；(4) 类型名 `FileSource`/`FileSink` 是具体类，等 IO1 的
`Source`/`Sink` interface 出现后再让它们实现之，是纯增量。

**分层**：基底 = 资源释放凭据与 `own` close（已随 NET0 启用）；库 = 两个类与其方法。

**备选**
- (b) v1 不定义显式流，L6 的这一子项移到 v1.x，Guide 13 的“后继合同”改写为“v1 不提供”：
  省去 M 级工作，但大文件只能整读（`readText` 有上限）。
- (c) 写入端带库缓冲：吞吐更好，但“drop 丢数据”成为可观察风险，Z5 要求文档明示，且需要
  `ExplicitConsume`（D11 预留）才能强制 close。

**依赖**：`own` receiver 方法与资源类型的词法析构（NET0 已走通相同路径，见
[SPEC-0927](../archive/specs/0927-net0-socket-owner-adapter.md)）；新增 runtime 系统调用须遵守 Z3。
不新增诊断码。**规模**：M。

---

## 4. 库表面

### 4.1 `koven.time` 与 `koven.math` 扩展成员（L6b，Z2）

**现状**：`koven.math` 基础函数已由 v0.56 启用；`pow` 等扩展成员与 `koven.time` 等待 §3.1。
Z2（未启用候选）要求：单调时刻、时长、日历时间三类；`sleep` 只接受 `Duration`；包名
`koven.time`/`koven.math`；超越函数不保证跨平台逐位一致。

**命名冲突（须裁定）**：Z2 用的是 Rust 的名字（单调 `Instant`、日历 `SystemTime`）。Kotlin 中
`kotlin.time.Instant` 是**日历时刻**（`Clock.System.now()`），单调时刻是 `TimeMark`
（`TimeSource.Monotonic.markNow()`）。按“命名靠拢 Kotlin”，推荐采用 Kotlin 的名字，否则
`Instant` 同名异义。

**推荐方案**

```kotlin
import koven.time.*

val mark = markNow()
sleep(250.milliseconds)
val elapsed: Duration = mark.elapsedNow()
println("${elapsed.inWholeMilliseconds} ms")

val took = measureTime { work() }
val now: Instant = systemNow()
println("${now.epochSeconds}")
```

| 声明（`koven.time`）                                                                                                                   | 合同                                                      | Kotlin 对应                                                     |
| ---------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------- | ------------------------------------------------------------- |
| `value class Duration`                                                                                                             | 内部为 `Long` 纳秒；按 value class 规则满足 `Equatable`、`Hashable` | `kotlin.time.Duration`                                        |
| `val Int.nanoseconds/microseconds/milliseconds/seconds/minutes/hours/days: Duration`，`Long` 同组，`Double` 同组                         | 扩展属性；整数溢出 abort；`Double` 按纳秒取最近、半数取偶，NaN 与溢出 abort      | `Duration.Companion` 上的同名扩展属性                                 |
| `Duration.inWholeNanoseconds/inWholeMicroseconds/inWholeMilliseconds/inWholeSeconds/inWholeMinutes/inWholeHours/inWholeDays: Long` | 向零截断                                                    | 同名属性                                                          |
| `Duration.plus(other)`、`minus(other)`、`compareTo(other): Int`、`isNegative()`、`absoluteValue`                                       | 溢出 abort                                                | 同名（Kotlin 中前三者是 `operator`）                                   |
| `TimeMark`、`markNow(): TimeMark`、`TimeMark.elapsedNow(): Duration`                                                                 | 单调时钟；同一进程内两次读数不回退                                       | `TimeSource.Monotonic.markNow()`、`ValueTimeMark.elapsedNow()` |
| `measureTime(block: () -> Unit): Duration`                                                                                         | block 为 Borrow 回调，同步调用一次                                | `kotlin.time.measureTime`                                     |
| `value class Instant`、`systemNow(): Instant`、`Instant.epochSeconds: Long`、`Instant.nanosecondsOfSecond: Int`                       | 系统时钟，可回退；不含时区、历法、格式化                                    | `Clock.System.now()`、`kotlin.time.Instant`                    |
| `sleep(duration: Duration): Unit`                                                                                                  | 非正时长立即返回；被信号中断后睡足剩余时长；之后单调时钟前进不少于 `duration`            | Kotlin 通用库无；JVM `Thread.sleep(Duration)`，协程 `delay(Duration)` |

偏离与理由：
- **取时入口用顶层函数**：v1 不支持嵌套声明（[Guide 08](../guide/08-class-family-members.md) 拒绝嵌套
  class-family），写不出 `TimeSource.Monotonic.markNow()` 与 `Clock.System.now()`。顶层函数取
  Kotlin 链末段的名字；日后有嵌套 object 时再加 Kotlin 原形，是纯增量。
- **Duration 无运算符、无 `INFINITE`**：v1 未启用 `operator`，先以 Kotlin 运算符背后的方法名
  提供 `plus`/`minus`/`compareTo`，日后补 `operator` 标记不改签名；溢出 abort 与 Koven 整数
  溢出规则一致，Kotlin 的饱和到 `INFINITE` 不采用。
- **Duration 暂不实现 Display**：Kotlin 的 `toString`（`1h 30m`、`1.5s`）格式规则多，v1 先用
  `inWholeX` 输出；以后实现 Display 是纯增量。
- **`Duration.ZERO`**：取决于 `const val` 是否接受 value class；不接受时 v1 不提供，用 `0.seconds`。

`koven.math` 扩展成员（§3.1 落地后）：

| 声明                                                                                     | 合同                                 | Kotlin 对应 |
| -------------------------------------------------------------------------------------- | ---------------------------------- | --------- |
| `Double.pow(x: Double)`、`Double.pow(n: Int)`、`Float.pow(x: Float)`、`Float.pow(n: Int)` | IEEE `pow`；不保证跨平台逐位一致；特殊值同 C `pow` | 同名        |
| `Int/Long/Float/Double.absoluteValue`                                                  | 整数在 `MIN_VALUE` 处 abort（同 `abs`）   | 同名属性      |
| `Int.sign: Int`、`Long.sign: Int`、`Float.sign: Float`、`Double.sign: Double`             | -1、0、1（浮点 NaN 为 NaN，保留 `±0.0`）     | 同名属性      |

**分层**：基底全部来自 §3.1；`koven.time` 还需要单调/系统时钟与 sleep 三个 runtime 入口（Z3）；其余是库。

**备选**：(b) 沿 Z2 的 Rust 式命名；(c) 只做单调时钟与 `sleep`，日历时刻移出 v1；
(d) 本批同时为可信标准源开放 `operator fun`（基底扩大，`d1 + d2`、`d1 < d2` 可写）；
(e) 把 `Duration` 做成编译器内建类型以获得运算符（与内核优先相悖）。

**依赖**：§3.1；不依赖 E3。可选扩展：三角/指数/对数函数；`PI`/`E` 需要 `const val` 接受 `Double`；
`roundToInt`/`roundToLong`（Kotlin 语义为半数向正无穷，与已启用的 `round` 半数取偶不同，NaN 时须
abort 并配 `OrNull`）。这三项列入裁定清单，默认不纳入。**规模**：M。

### 4.2 owned 集合算法（S3，Z7）

**现状**：路线图 S3：map/filter/fold/sort/contains/indexOf/reverse。[collection r3](collection-algorithm-ownership-r3.md)
已收敛：子序列默认借用视图、物化必须显式、`consume()` 立即取得所有权；`filter` 视图需要 N1b，
属 X04（v1.x）。Guide 12：三种顺序容器是不同名义类型，没有隐式转换。用户已同意 `swap(i, j)`
（[集合后续](collection-api-followups.md#元素对换2026-11-10-增补)）。

**问题**：v1 能给出哪些“结果为 owned 值”的算法，同时不提前锁死 r3 规划给视图的名字。

**推荐方案**：算法放在 `koven.algorithms`（与 `take`/`drop` 一致，须显式 import），在 `Array`、
`List`、`MutableList`、`View` 四个 receiver 上声明同签名（纯库，不新增隐式转换）。

| 算法                      | 签名（以 `List<T>` 为例）                                                              | 说明                                        |
| ----------------------- | ------------------------------------------------------------------------------- | ----------------------------------------- |
| `map`                   | `fun <T, R> List<T>.map(transform: (T) -> R): List<R>`                          | 元素以 Borrow 交给 lambda；按索引升序各调用一次；依赖 S2     |
| `fold`                  | `fun <T, R> List<T>.fold(own initial: R, operation: (own R, T) -> R): R`        | 累加器 owned 交接，允许 `MoveOnly` 累加器（如拼 String） |
| `contains`              | `fun <T : Equatable> List<T>.contains(element: T): Boolean`                     | 实参 Borrow                                 |
| `indexOf`               | `fun <T : Equatable> List<T>.indexOf(element: T): Int`                          | 未找到为 -1                                   |
| `reverse`               | `inout fun <T> MutableList<T>.reverse(): Unit`（`Array` 同形）                      | 原地，任意 `T`，零复制（批次 B）                       |
| `sort`、`sortDescending` | `inout fun <T : Comparable> MutableList<T>.sort(): Unit`（`Array` 同形）            | 原地稳定排序（批次 B）                              |
| `sortBy`                | `inout fun <T, R : Comparable> MutableList<T>.sortBy(selector: (T) -> R): Unit` | 每元素调用 selector 一次                         |
| `sortWith`              | `inout fun <T> MutableList<T>.sortWith(comparator: (T, T) -> Int): Unit`        | 负、零、正表示小于、等于、大于                           |
| `retainAll`、`removeAll` | `inout fun <T> MutableList<T>.retainAll(predicate: (T) -> Boolean): Boolean`    | 原地过滤；被移除元素在谓词返回后按原索引升序各析构一次；返回是否移除了元素     |

- **`filter` 不在 v1**：名字留给 N1b 视图（r3 §3.1）。v1 的过滤需求由 `retainAll`/`removeAll`
  覆盖，它们对 `MoveOnly` 元素也零复制。
- **不提供 `sorted()`/`reversed()`**：返回新集合需要物化或视图，随 X04 与显式 clone 一起定。
- 浮点排序：`sort` 对 `Float`/`Double` 用全序（`-0.0 < 0.0`，NaN 排在最后，各 NaN 视为相等），
  与 Kotlin `sorted()` 一致；与 `<` 的 IEEE 比较不同，须在条文中写明。
- 回调合同沿用 §4.3。原地算法在执行期间对 receiver 持有 exclusive loan，回调不能访问该容器（L0135）。
- 原地算法的实现只用 `swap(i, j)` 与已有成员，写在 `.ko` 中，不按算法名开 intrinsic。

Z7 核对表（名字 × Kotlin × 接收者泛化后是否仍成立）：

| 名字                                                                     | Kotlin 对应                                 | receiver 换成 `Iterable<T>` 或视图后 |
| ---------------------------------------------------------------------- | ----------------------------------------- | ------------------------------ |
| `map`、`fold`、`contains`、`indexOf`、`forEach`、`any`、`all`、`none`、`count` | `Iterable<T>` 上同名                         | 成立                             |
| `sort`、`sortBy`、`sortWith`、`sortDescending`、`reverse`                  | `MutableList<T>`/`Array<T>` 上同名，原地        | 成立（只对可变容器，不需泛化）                |
| `retainAll`、`removeAll`（谓词版）                                           | `MutableList<T>`/`MutableIterable<T>` 上同名 | 成立                             |
| `indexOf` 的 -1 约定                                                      | 同 Kotlin                                  | 成立；视图上为视图内偏移                   |

**Kotlin 对应**：名字与原地/返回新值的划分全部取 Kotlin。偏离：`sortWith` 收函数类型而不是
`Comparator`（v1 无 interface 值，调用写法 `sortWith { a, b -> ... }` 与 Kotlin 一致）；
`fold` 的 `own` 标记是 Koven 所有权的显式化。

**分层**：基底 = §3.1（含 `inout` receiver）、§3.2；库 = 全部算法；`swap(i, j)` 是编译器绑定成员。

**备选**
- (b) 提供 `filter`，限 `T : Copyable`，返回复制的 `List<T>`：最像 Kotlin，但之后 `filter` 就不能再改成
  r3 的视图（公开签名只能增加），N1b 视图只能另起名字。
- (c) 引入 r3 的 `consume().filter { }`：需要新类型 `ConsumingSeq<T>`（暂名）及其链内单次使用规则，
  适合与 X04 一起做。
- (d) 原地算法改为编译器绑定成员（同 `add`/`removeAt`），不开放 `inout` 扩展：省掉 §3.1 的 `inout`
  部分，但每个算法一个 intrinsic。

**依赖**：§3.1、§3.2（map、sortBy）；`Comparable` 上界在 Char/浮点/String 实例上的 lowering（L1 note
所列后继）；`inout` 扩展与原地算法的 native 依赖 E3。新增 `in`/`!in` 作用于顺序容器为可选的糖，
列入裁定。**规模**：M（批次 A：map/fold/contains/indexOf；批次 B：原地算法与 `swap`）。

### 4.3 forEach 与 List/Map 高层基础 API（L16）

**现状**：路线图 L16：“同步、非逃逸 Borrow 回调的 forEach 与 List/Map 高层基础 API”，依赖 S1
（已完成：非逃逸闭包以独占借用捕获 `var`）与 N04（Borrow 函数参数的 callable view，见
[ADR-0034 §3](../adr/accepted/0034-refine-closures-and-callable-views.md#3-borrow-函数参数使用不拥有的-callable-view)）。
Guide 12 已有同形先例：`Map.withValue(key, action: (borrow V) -> Unit)`。现行 Guide 没有 `isEmpty`。

**推荐方案**（`koven.algorithms`，Array/List/MutableList/View 同签名；Map 另列）

| 接收者                | 成员                                                                                          | Kotlin 对应                                                         |
| ------------------ | ------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- |
| 顺序容器与 View         | `isEmpty(): Boolean`、`isNotEmpty(): Boolean`                                                | 同名                                                                |
| 顺序容器与 View         | `forEach(action: (T) -> Unit)`、`forEachIndexed(action: (Int, T) -> Unit)`                   | 同名                                                                |
| 顺序容器与 View         | `any(predicate: (T) -> Boolean)`、`all(...)`、`none(...)`：短路；`count(predicate)`：全量            | 同名                                                                |
| `Map`/`MutableMap` | `isEmpty()`、`isNotEmpty()`、`forEach(action: (K, V) -> Unit)`、`containsKey(key: K): Boolean` | 同名；Kotlin 通用库的 `Map.forEach` 收 `Map.Entry`，`{ k, v -> }` 是 JVM 重载 |
| 顺序容器与 View         | `first(): borrow T from this`、`last(): borrow T from this`，空则 abort（批次 C）                   | 同名；Kotlin 返回值、空时抛异常                                               |

```kotlin
import koven.algorithms.*

var total = 0
names.forEach { total = total + it.byteLength() }     // 可变捕获 total（S1）
if (scores.any { it > 90 }) println("someone passed")
ages.forEach { name, age -> println("${name}: ${age}") }
```

**回调合同（S3、L16 共用）**
1. 回调形参都是 Borrow 函数类型（callable view）：同步、非逃逸，可传普通、可变（S1）或 `move` 闭包，
   不要求 `move`；不受 ADR-0034 §4 的 Value 位置限制。
2. 元素以 Borrow 交付；回调不能保存、返回或经 move 闭包捕获元素（L0137/L0138）。
3. 按索引升序（Map 按插入序）每个元素至多调用一次；`any`/`all`/`none` 得出结果即停止。
4. 回调执行期间 receiver 持有 shared loan（原地算法为 exclusive），回调内修改同一容器报 L0135。
5. 回调内 `return` 只结束本次回调（相当于 Kotlin 的 `return@forEach`），不能 `break`/`continue`
   外层循环；这是 Guide 03“嵌套 callable 的 return 只属于它自己”的直接结果，与 Kotlin `inline` 下的
   非局部 return 不同，须在条文中写明。
6. 回调内 abort 不展开，不保证后续清理（同现行 Abort 合同）。

**分层**：基底 = callable view（已有）、§3.1；糖 = 无；库 = 全部成员。`first`/`last` 另需借用结果经
扩展声明交付（§3.1 结果维度的第三项）。

**备选**：(b) `forEach` 等做成编译器绑定成员，不等 §3.1；(c) Map 的 forEach 用单个 Pair 形参：
Pair 字段是 owned 值，借用交付需要新的借用 Pair 形态，不推荐。

**依赖**：§3.1；S2（`forEachIndexed` 不需要，`map` 需要）；`first`/`last` 依赖 E3 借用结果的跨调用延续。
不新增诊断码。**规模**：M。

### 4.4 非空 `mapOf`（S6）

**现状**：[Guide 12 Map](../guide/12-collections-destructuring.md#map--mutablemap-键值容器所有权规范)
只预声明空的 `mapOf()`、`mutableMapOf()`；[§MutableMap 的消费式只读移交](../guide/12-collections-destructuring.md#mutablemap-的消费式只读移交)：
“非空 mapOf 参数语法仍留待后继合同”。标准 `Pair` 与中缀 `to` 已由 v0.51 启用
（[Guide 02](../guide/02-names-files-packages.md#标准-pair)）。

**推荐方案**

```kotlin
val ages = mapOf("ann" to 31, "bob" to 27)              // Map<String, Int>
val big: Map<String, Long> = mapOf("a" to 1, "b" to 2)  // expected 类型流入 to 的两侧
val m = mutableMapOf("x" to listOf(1), "x" to listOf(2))   // 重复键：后者覆盖
```

1. `mapOf(e1, ..., en)` 与 `mutableMapOf(e1, ..., en)`（n ≥ 1）是编译器预声明构造，与 `listOf`
   同类（不依赖 `vararg`）。每个实参的类型必须是 `Pair<K, V>`，按值移入（`Copyable` 复制）。
2. **推导**：有 expected `Map<K, V>`/`MutableMap<K, V>` 时，每个实参按 expected `Pair<K, V>` 检查；
   实参直接写成 `a to b` 时，`K`、`V` 分别作为 `a`、`b` 的 expected 类型（使整数字面量可定型为
   `Long`、`null` 可作值）。无 expected 时取第一个实参的静态 `Pair` 类型，其余必须同型
   （与 `listOf` 一致，不求公共父类型）。`K` 不满足 `Hashable` 报 L0161。
3. **求值与插入**：先从左到右求值全部实参，再按源码顺序插入；等价于对空 Map 依次 `put`。
4. **重复键**：后出现的值覆盖，位置保持首次出现处（同 Kotlin `LinkedHashMap` 与现行 put 规则）；
   被覆盖的旧键与旧值在该次插入时各析构一次（沿用 put）。不做编译期重复键检测。
5. 构造中途 abort 不承诺清理（与 `listOf` 相同）。

**Kotlin 对应**：`mapOf(vararg pairs: Pair<K, V>)`、`mutableMapOf(...)`，重复键语义一致。
偏离：只按首个实参或 expected 类型定型，不求公共父类型。

**分层**：基底 = 预声明构造与 expected 流入 `to`（Phase 2）；糖 = `to`（已有）；库 = 无。

**备选**：(b) 编译期拒绝字面量重复键：Kotlin 不做，且 v1 没有警告级诊断；
(c) 等 X11 的 `vararg` 后改为库函数：v1 内不可用。

**依赖**：无 E3（插入与覆盖已由 Map native 实现）；不新增诊断码。**规模**：S。

---

## 5. 扫描补遗

逐条扫描 `v1.json` 中 guide = needed 的 v1 条目，以及 Guide 中“另行定义”“后继合同”“另行启用”
“后续版本”等字样，结果如下：

| 来源                            | 内容                                          | 结论                                                                                                                              |
| ----------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| 路线图 L11（must，guide = needed）  | 泛型体内未约束 `T` 的析构轨道                           | [Guide 10](../guide/10-ownership-borrowing-drop.md#双轨析构策略纯内存与资源类型) 已写“尚未实例化的类型参数……按资源类型处理”；只需把路线图 guide 字段改为 enabled，实现另验       |
| 路线图 L3b（must，guide = needed）  | OrNull、浮点↔整数、Char 码点                        | Guide 04 v0.59/v0.60 已启用全部；路线图字段过时，改为 enabled                                                                                   |
| 路线图 L5（must）与 Guide 13        | “其余文本 API 仍待后继合同”                           | 没有列出具体缺口。建议裁定：v1 以现有文本表面收口，或从候选（`isEmpty`/`isNotEmpty`、`List<String>.joinToString(separator)`、`repeat`、`replace`）中选定，名字取 Kotlin |
| 路线图 L6                        | `Directory.list`、`stdin.readLine` 待实现       | 条文已启用，纯实现，不在本页                                                                                                                  |
| 路线图 N04                       | Value 模式函数参数与闭包存储                           | Guide 07 已允许 move 闭包存储；属 ADR-0034 §4 的实现范围，不是条文缺口                                                                               |
| Guide 13 网络                   | TCP 连接、读写、UDP“随后续版本另行启用”                    | 不在 v1 路线图，本页不处理                                                                                                                 |
| Guide 13 Rc、Guide 11、Guide 12 | `Weak`、Copyable opt-out、`Array<T, N>`、自定义索引 | 分属 X05（v1.x）与 v2，不在 v1                                                                                                          |
| Guide 06                      | “不启用固定点或 borrow var”                        | 随 §3.4 一并修改                                                                                                                     |
| Guide 15 第 9 行                | 自定义访问器不支持                                   | 随 §3.1 改为“用户源码不支持”                                                                                                              |

## 6. 启用批次与顺序

Guide 启用不等于实现完成；分批依据是“条文本身是否依赖尚未验收的所有权规则”。

| 批次 | 建议版本         | 内容                                                                                                                                                                                                              | 前置                                                           |
| -- | ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| A  | v0.82        | §3.1（`borrow` receiver、扩展属性、标量与集合 receiver、owned 结果）、§3.2 S2、§3.5 exitProcess、§4.1 time 与 math 扩展、§4.2 的 map/fold/contains/indexOf、§4.3 除 first/last 外、§4.4 mapOf；§3.3 N09 的澄清句；Guide 15 访问器条文；路线图 L11/L3b 字段同步 | 无 E3 依赖；§3.1 扩展属性须先过 F5 语法门禁                                 |
| B  | v0.83        | §3.1 的 `inout` receiver、§4.2 的原地算法与 `swap(i, j)`、§3.6 显式流                                                                                                                                                       | 条文可随 A 后立即启用；native 交付依赖 E3 对 Inout receiver 与资源 `own` 方法的支撑 |
| C  | 等 E3 与内核生产接入 | §3.4 `borrow var`、§4.3 的 `first`/`last`（借用结果经扩展交付）、N09 实现                                                                                                                                                       | 回边并集与重绑定规则先在离线内核验收（内核生产接入 SPEC-0944 路线）；F5 语法门禁              |

顺序理由：A 内各项互不依赖，S2 与 §3.1 是 S3/L16 的共同前置，应作为 A 的首个 Spec；
B 只比 A 多一个 `inout` receiver 维度，与 A 分开是为了让 A 的条文不承诺尚无 native 路径的形状；
C 的条文本身依赖内核规则，先启用条文会让 Guide 承诺未经证明的 loan 生命周期。

## 7. 非目标

用户源码声明扩展或访问器；`operator` 重载（除非 Q-E5 选 b）；视图 `filter`、惰性序列、`ConsumingSeq`；
可写游标；`use { }`；缓冲写入；时区、历法、格式化；随机数；`Iterable`/`Iterator` interface；
v2 的 interface 值、`Shareable`，v3 协程。

## 8. 用户裁定清单

每条都可直接回答“是/否”或在选项中选一个；【推荐】为本页倾向。

**A. 可信扩展声明（§3.1）**

- **Q-A1** 把现有 String 扩展与 N1a 扩展合并为一项“可信扩展声明”基底：receiver 为八种整数、`Float`、`Double`、`Char`、`Boolean`、`String`、`Array`/`List`/`MutableList`/`View`，结果可为 owned 值，仍只限可信标准源声明？是/否【推荐：是】
- **Q-A2** 扩展属性的写法：(a) 照 Kotlin `val Int.seconds: Duration get() = ...`，只在可信标准源解析，同时把 Guide 15“v1 不支持自定义访问器”改为“用户源码不支持”【推荐】；(b) 不引入属性，改为 `5.seconds()` 函数形式（与已裁定的“扩展属性对齐 Kotlin”不符）
- **Q-A3** “Duration 以开放扩展属性对齐 Kotlin”中的“开放”指：(a) 标准库以扩展属性公开，用户只能调用，用户声明扩展随 X11（v2）【推荐】；(b) v1 即允许用户源码声明扩展属性
- **Q-A4** 可信扩展的 receiver mode 增加 `inout`（只限 `Array`、`MutableList`），用于原地算法？(a) 是【推荐】；(b) 否，原地算法改为编译器绑定成员
- **Q-A5** 用户源码声明扩展或访问器时：(a) 新增一个专用诊断码【推荐】；(b) 沿用现有 L0076/L0164

**B. 泛型推导（§3.2，S2）**

- **Q-B1** 采用两段式推导：先由 receiver 与非 lambda 实参推导，再按源码顺序逐个 lambda（其参数类型须已完全确定）读取返回类型补解？是/否【推荐：是】
- **Q-B2** 适用范围：(a) 按非 lambda 信息过滤后恰剩一个候选【推荐】；(b) 多候选也各自在隔离 trial 中做两段式
- **Q-B3** 多个 lambda 实参时，后一个可使用前一个 lambda 补解出的类型参数？是/否【推荐：是】

**C. 借用（§3.3、§3.4）**

- **Q-C1** N09：确认 Guide 10 现有条文已覆盖泛型类的 `borrow T from this`，只补一句澄清、不升版本，N09 作为 E3 后续的纯实现项？是/否【推荐：是】
- **Q-C2** S7 拼写：(a) `borrow var cur: T = e`【推荐】；(b) `var cur: borrow T = e`
- **Q-C3** S7 规则采用“只读、单根、重绑定先建新 loan 再结束旧 loan、回边来源取并集、绑定槽不可取址”，并等离线内核验收后再启用？是/否【推荐：是】
- **Q-C4** S7 允许借用 nullable 存储的游标（`borrow var cur: Node? = list.head`，loan 确定存在、payload 可为 null）？是/否【推荐：是】

**D. 进程与资源（§3.5、§3.6）**

- **Q-D1** `exitProcess` 放在 `koven.system`，须显式 import（同 Kotlin `kotlin.system.exitProcess`）？是/否【推荐：是】
- **Q-D2** `exitProcess` 不运行任何 drop/`deinit`、不隐式 join 其他线程、不关闭用户资源，任何线程调用都结束整个进程？是/否【推荐：是】
- **Q-D3** `status` 取值：(a) 任意 `Int`，宿主观察到低 8 位【推荐】；(b) 只接受 0–255，越界 abort
- **Q-D4** `kovenc test` 中调用 `exitProcess` 时按实际退出码判定（`exitProcess(0)` 记为 passed），不额外识别？是/否【推荐：是】
- **Q-D5** v1 是否定义显式流 owner：(a) 是，最小的 `FileSource`/`FileSink`【推荐】；(b) 否，L6 的这一子项移到 v1.x，Guide 13 改写为“v1 不提供”
- **Q-D6** 流的入口命名：(a) kotlinx-io 风格 `File.source(path)`、`File.sink(path, append)`，类型 `FileSource`/`FileSink`【推荐】；(b) JVM 风格 `File.reader(path)`/`File.writer(path)`，类型 `FileReader`/`FileWriter`
- **Q-D7** v1 的 `FileSink` 不带库缓冲（缓冲包装留给 IO1）？是/否【推荐：是】
- **Q-D8** 流的 close 合同完全沿用 `TcpListener`（`own close(): Result`、Ok/Err 都消费、二次 close 编译期拒绝、宿主至多关闭一次、未 close 时尽力关闭并丢弃错误），并以此满足 Guide 13 对“close 幂等性”的要求？是/否【推荐：是】

**E. 时间与数学（§4.1，L6b）**

- **Q-E1** 时间类型命名：(a) 按 Kotlin：单调时刻 `TimeMark`、日历时刻 `Instant`、时长 `Duration`【推荐】；(b) 按 Z2：单调 `Instant`、日历 `SystemTime`（与 Kotlin 的 `Instant` 同名异义）
- **Q-E2** 取时入口（v1 无嵌套 object，写不出 `TimeSource.Monotonic.markNow()`/`Clock.System.now()`）：(a) 顶层函数 `markNow()`、`systemNow()`，日后加 Kotlin 原形【推荐】；(b) 先为可信标准源开放“object 内嵌 object”，原样拼写；(c) 其他名字（请给出）
- **Q-E3** v1 提供日历时刻 `Instant`（只含纪元秒与纳秒，无时区与格式化）？是/否【推荐：是】
- **Q-E4** `Duration` 的表示与溢出：(a) `Long` 纳秒，构造与运算溢出 abort，不提供 `INFINITE`【推荐】；(b) 对齐 Kotlin，溢出饱和到 `INFINITE`
- **Q-E5** `Duration` 的运算：(a) v1 只提供 `plus`/`minus`/`compareTo` 普通方法，日后补 `operator` 标记【推荐】；(b) 本批为可信标准源开放 `operator fun`；(c) 把 `Duration` 做成编译器内建类型
- **Q-E6** `Duration` 在 v1 实现 `Display`（格式同 Kotlin `Duration.toString()`）？是/否【推荐：否，以后纯增量】
- **Q-E7** `sleep(duration: Duration)` 放在 `koven.time`，非正时长立即返回，被信号中断后睡足剩余时长？是/否【推荐：是】
- **Q-E8** math 扩展成员首批为 `pow`（四个重载）、`absoluteValue`、`sign`？是/否【推荐：是】
- **Q-E9** 是否同批纳入 `roundToInt`/`roundToLong`（Kotlin 语义半数向正无穷，NaN abort 并配 `OrNull`）？是/否【推荐：否】
- **Q-E10** 三角、指数、对数函数是否随本批启用（不保证跨平台逐位一致）？是/否【推荐：否，另批】
- **Q-E11** 让 `const val` 接受 `Double`，以提供 `PI`、`E`？是/否【推荐：否，另批】

**F. 集合算法（§4.2，S3）**

- **Q-F1** 算法放 `koven.algorithms`、须显式 import（与 `take`/`drop` 一致）？(a) 是【推荐】；(b) 否，进入内建环境自动可见（同 Kotlin）
- **Q-F2** 每个算法在 `Array`/`List`/`MutableList`/`View` 上各声明同签名，不新增隐式转换？是/否【推荐：是】
- **Q-F3** `filter`：(a) v1 不提供，名字留给 N1b 视图；改供原地 `retainAll`/`removeAll`【推荐】；(b) 提供 `filter`，限 `T : Copyable`，返回复制的 `List<T>`（此后不能改成视图）；(c) 引入 `consume().filter { }` 与 `ConsumingSeq<T>`
- **Q-F4** 原地排序 `sort`/`sortDescending`/`sortBy`/`sortWith`（`MutableList` 与 `Array`），稳定排序？是/否【推荐：是】
- **Q-F5** `Float`/`Double` 排序用全序（NaN 最后、`-0.0 < 0.0`，同 Kotlin）？是/否【推荐：是】
- **Q-F6** v1 不提供返回新集合的 `sorted()`/`reversed()`（随 X04 与显式 clone）？是/否【推荐：是】
- **Q-F7** 让 `x in list` / `x !in list` 作用于三种顺序容器与 `View`（要求 `T : Equatable`，等价于 `contains`）？是/否【推荐：是】
- **Q-F8** `fold` 的初值与累加器以 `own` 交接（`(own R, T) -> R`），允许 `MoveOnly` 累加器？是/否【推荐：是】
- **Q-F9** `sortWith` 收函数类型 `(T, T) -> Int`（v1 无 `Comparator` interface 值，调用写法与 Kotlin 相同）？是/否【推荐：是】

**G. 高层 API（§4.3，L16）**

- **Q-G1** 首批成员：顺序容器与 `View` 的 `isEmpty`、`isNotEmpty`、`forEach`、`forEachIndexed`、`any`、`all`、`none`、`count`；`Map` 的 `isEmpty`、`isNotEmpty`、`forEach { k, v -> }`、`containsKey`？是/否（可逐个删减）【推荐：是】
- **Q-G2** 回调合同：Borrow 函数参数、同步非逃逸、元素以 Borrow 交付、lambda 内 `return` 只结束本次回调（相当于 Kotlin `return@forEach`）、不能 `break`/`continue` 外层？是/否【推荐：是】
- **Q-G3** `first()`/`last()` 以 `borrow T from this` 返回、空则 abort，放在批次 C？是/否【推荐：是】

**H. 非空 mapOf（§4.4，S6）**

- **Q-H1** 非空 `mapOf(...)`/`mutableMapOf(...)` 作为编译器预声明构造（同 `listOf`，不依赖 `vararg`）？是/否【推荐：是】
- **Q-H2** 有 expected `Map<K, V>` 时向每个 `a to b` 的两侧传播 `K`/`V`；无 expected 时以首个实参定型、其余须同型？是/否【推荐：是】
- **Q-H3** 重复键后者覆盖、位置保持首次出现处、被覆盖的旧键值在插入时各析构一次，不做编译期重复检测？是/否【推荐：是】
- **Q-H4** 先从左到右求值全部实参，再按序插入？是/否【推荐：是】

**X. 补遗与批次（§5、§6）**

- **Q-X1** L5 文本 API：(a) v1 以现有表面收口，余项移到 v1.x【推荐】；(b) 增补以下若干（请勾选）：`isEmpty`/`isNotEmpty`、`List<String>.joinToString(separator)`、`repeat`、`replace`
- **Q-X2** 把路线图 L11、L3b 的 guide 字段改为 enabled（条文已在 Guide 10、Guide 04）？是/否【推荐：是】
- **Q-X3** 认可 §6 的三批划分（A = v0.82、B = v0.83、C 等 E3 与内核）及 A 内以 §3.1 + §3.2 为首个 Spec 的顺序？是/否【推荐：是】

## 9. 裁定结果（2026-12-14）

外部评审给出逐项建议，用户采纳并拍板四项。下表只记录结论；启用仍以 Guide 为准。

| 组 | 结论                                                                                                                                                                                                         |
| - | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A | A1 是；A2 a（扩展属性只给可信标准源的无存储只读 getter，用户只调用；新增语法须先过 F5 门禁）；A3 a，用户扩展留 v2（用户拍板）；A4 a，`inout` receiver 放第二批；A5 a，专用码（L0176），保留 L0076/L0164 的其他含义。统一扩展查找、可信来源与 receiver 契约，不按函数名加白名单；先按语法建树，再按可信来源拒绝             |
| B | B1 是；B2 a；B3 是。不回溯，不靠 body 猜 lambda 参数类型，`Nothing` 不提供解                                                                                                                                                    |
| C | C1 是（N09 只澄清，前端与 Refine 分别验收，不因澄清核销）；C2 a；C3 有条件是（等内核与生产路径验收）；C4 是（nullable 是槽内值可空，不是 loan 可空）                                                                                                             |
| D | D1 是；D2 改写后是（不跑 Koven 析构、不 join、不保证刷新，不等于 OS 不回收句柄）；D3 a（只承诺现行 Linux/macOS 观察低 8 位）；D4 否，`exitProcess(0)` 不记测试通过（用户拍板）；D5 b，显式流移出 v1.0 到 v1.x（用户拍板）；D6 a、D7 是、D8 改写后是（Ok/Err 都消费、宿主至多执行一次，不称“幂等”），为后续显式流保留 |
| E | E1 a，按 Kotlin 命名 TimeMark / Instant / Duration，替换 Z2（用户拍板）；E2 a；E3 是；E4 a；E5 a；E6 否；E7 是；E8 是；E9/E10/E11 否。墙钟不得做超时；Duration 补齐小数构造舍入、NaN/∞ 与边界                                                             |
| F | F1 a；F2 限定后是（只读算法四种 receiver 对齐，原地算法只给 Array/MutableList）；F3 a；F4 是；F5 是；F6 是；F7 限定后是（左先右后、各求值一次）；F8 MoveOnly fold 延后、不用未定签名占位（用户确认）；F9 是                                                                  |
| G | G1 是（`containsKey` 只作 `contains` 别名）；G2 是；G3 有条件是、放 C，须同时设计不 abort 的形式                                                                                                                                     |
| H | H1–H4 是；补 `?` 提前返回时已形成 Pair 的精确清理用例                                                                                                                                                                        |
| X | X1 a；X2 是（只更正规范状态，不自动标实现完成）；X3：A/B/C 作批次名保留，不再绑定 v0.82/v0.83；先拆可信扩展与 S2 两个可独立验收的改动                                                                                                                         |

首批启用为 Guide v0.89（[启用账本](../archive/migrations/v0.89-enablement.md)），实现见 SPEC-0966 与 SPEC-0967。
集合算法 map/fold/contains/indexOf 与 L16 高层 API（不含 first/last、顺序容器 `in`）由 Guide v0.91 启用（[启用账本](../archive/migrations/v0.91-enablement.md)），实现见 SPEC-0980 与 SPEC-0972。

2026-12-15 补充裁定（用户）：`fold` 采用 `own initial`、`(own R, T) -> R`，v1 暂限 `R : Copyable`，日后只放宽上界；浮点 `contains`/`indexOf` 按 IEEE `==`，有意偏离 Kotlin；顺序容器 `x in list`/`x !in list`（F7）为无需 import 的预声明能力，另开增量启用。

2026-12-15 第二次补充裁定（用户）：

- **F7**：`x in c` / `x !in c` 作用于 `Array`/`List`/`MutableList`/`View`，无需 import，`T : Equatable`，左先右后各求值一次，
  按 `contains` 合同比较（IEEE `==`），`!in` 取反；不接受可空容器，按类型不匹配报 L0084；诊断沿用 L0084/L0161。
  右侧不是可 `in` 类型时现报 L0165，本批不改，记为后续项。
- **E8（部分）**：`Double.pow(Double)`、`Double.pow(Int)`、`Float.pow(Float)`、`Float.pow(Int)` 作为 `koven.math` 可信扩展函数，
  须显式 import；语义取 Kotlin 对应函数，NaN、∞ 与特殊值按 IEEE/C `pow`；Guide 已有的 Float/Double 数学合同沿用。
- **`koven.time` 整体推迟**，原因：Duration 的构造入口（`Int.seconds` 等）、`inWholeX`、`absoluteValue`、`sign` 都是扩展属性，
  而扩展属性的表面语法门禁（§10.3）尚未放行；不以 `toDuration(unit)` 函数形式替代，待扩展属性开放后按属性提供。
  届时 `measureTime` 保留，可变捕获回调的 native 缺口（与 `forEach` 相同的既有闭包限制）记为已知限制；
  `Instant` 不支持相减（墙钟不得产生用于超时的 `Duration`）。math 的 `absoluteValue`、`sign` 同样随扩展属性启用。

同日定稿细则（用户）：`in` 左侧整数字面量随元素/键类型定型（Map 一并补写）；`when` 分支条件中的顺序容器 `in` 另开增量；诊断 primary 沿用 SPEC-0973 的位置；`Float.pow(Float)` 用 `powf`，`Float.pow(Int)` 经 `Double` 计算后收窄（Float 不经 Double 中转的例外）；`pow` 特殊值按 C，与 Kotlin/JVM 不同。

F7 与 `pow` 由 Guide v0.92 启用（[启用账本](../archive/migrations/v0.92-enablement.md)），实现见 SPEC-0973 与 SPEC-0974。

## 10. 扩展属性（Q-A2）的表面语法门禁

Q-A2 a 已裁定，但 `val R.name: T get() = e` 是新增表面语法，按[增量门禁](README.md#表面语法提案增量门禁仅限新增或修改表面语法)
须补齐下列 6 项并经评审放行后才能写入 Guide；v0.89 未包含本项。Bison 原始文法与报告只保存在本地 `.local-artifacts/`，不入库。

### 10.1 拟议条文（未启用）

```ebnf
top_level_declaration += extension_property ;
extension_property = "val", [ type_parameter_list ], qualified_type, ".", Identifier,
                     ":", type_ref, { NL }, "get", "(", ")", "=", expression ;
```

- 只在顶层（`parse_file` 与独立 `parse_declaration`）解析；block 内、class 体内不解析。
- `qualified_type` 的最后一个 `.Identifier` 是属性名，其前是 receiver 类型（与 `function_head` 相同的切分）。
- 只有 `= expression` 形式的 getter；没有 `get() { ... }`、setter、`var`、backing field 或 `field`。
- 读取 `recv.name`（不带括号）按[可信扩展声明](../guide/05-declarations-callables.md#可信扩展声明)的成员优先、import 可见与
  receiver 结构匹配规则解析为一次 getter 调用；结果为 owned 值。
- 非扩展属性的访问器（`val x: Int get() = 1`、class 体内 getter）不在本条文内，保持现行解析错误。

### 10.2 扩展属性表面语法增量门禁

1. **受影响入口与规则 ID**：`parse_file`（文件模式顶层声明）与 `parse_declaration`（独立声明入口）；`parse_block`、
   `class`/`interface` 成员体与 `parse_expression` 不变。唯一规范章节为 [Guide 05 可信扩展声明](../guide/05-declarations-callables.md#可信扩展声明)
   （在该节能力表中新增“成员种类：扩展函数 / 无存储只读计算扩展属性”，明示扩展属性同受 receiver 白名单、`borrow` mode、owned 结果、成员优先/显式 import/精确匹配以及 `L0176`（非可信源码）与 `L0164`（可信源码越界）分界约束）；
   [Guide 15 第 9 行](../guide/15-conformance-and-staging.md#不支持自定义属性-gettersetter)同步改写为“用户源码不支持自定义属性访问器；用户声明的属性访问始终直接对应存储字段，可信标准源的只读扩展属性见 Guide 05”并仅作链接不复述规则；
   [Guide 01 Trivia、换行与注释](../guide/01-lexical.md#trivia换行与注释)补一条换行续行例外说明；Guide 14 语法索引加一行。
   规则落在 F3e 声明切片的顶层 `val` 分派（`file.rs::parse_unmodified_declaration_item`）之后：顶层 `val` 后若为 `<`，或 `Identifier` 后经有界非变异前瞻确认为 `.`、匹配 `<...>` 后紧跟 `.`、或 `?` 紧跟 `.` 时进入扩展属性。
2. **纯 CFG 与冲突变化**：GNU Bison 2.3（`/usr/bin/bison`，macOS AArch64）最小顶层声明文法（`val`/`var`/带 receiver 的 `fun`、
   限定类型、分隔符 NL 与 `;`）实测：基线（`baseline.y`）**0 conflicts**；加入上面产生式（getter 前允许任意个 NL）后（`ext_prop_final.y`）**0 conflicts**。
   中间写法 `VAL tparams_opt qtype ...`（类型参数表为可空产生式）报 **1 shift/reduce**（前瞻 ID，归约空 `tparams_opt`
   与移入 `var_decl` 的 ID 冲突）；这是 LALR(1) 对空产生式的提前归约，不是真二义，按“有/无类型参数表”拆成两条显式
   产生式消除，未使用优先级指令。`val x: T` 后的 NL 不产生附着二义：扩展属性不能在类型后结束，普通变量声明此处
   需要 `=`，二者前缀已在顶层 `val` receiver 前瞻处分开。离线复现命令与哈希见 §10.4。
3. **软关键字、词法与换行影响**：不新增关键字，不改词法器；`get` 只在扩展属性 `: type_ref` 之后作为上下文词识别，其他位置仍是普通 `Identifier`（parser 级实证见 §10.4）。
   真实 parser 无 `NL` token，换行属于 `TriviaKind::Newline`，由 `gap_has_line_break(start, end)` 按相邻有效 token 间的字节间隙判定：
   - `: type_ref` 与 `get` 之间：越过所有空白、LF/CRLF、空行、行注释与含换行块注释，检查下一有效 token 为 `Identifier("get")` 且其后紧跟 `(`；`;` 阻断并报 `L0020`。
   - `get` 与 `(` 之间：**禁止跨行**（`!gap_has_line_break(get.end(), lparen.start())`，与 `block.rs::explicit_block_start` 的 `block {` 规则一致），防止 `get\n()` 误触发。
   - `)` 与 `=` 之间：允许同类空白/注释/换行间隙（`=` 不能起始顶层声明）。
   - 裸 CR（`\r`）仍由词法器报 `L0001 unexpected character`，不作为有效换行。
4. **恢复边界与资源合同影响（R1–R5）**：缺少 `get(` 或 `=` 时在对应位置报既有 `L0020`（`expected initializer` 同类锚点），恢复区间
   与 `parse_required_initializer` 相同（停在 `DeclarationStops::FILE` 与 `;`），不越过下一个顶层声明；未闭合 `get(` 按既有括号恢复。
   顶层 `val` 入口仅在 `val` 后做一次有界线性前瞻（检查 `<`、`Identifier .`、`Identifier <...> .` 或 `Identifier ? .`，遇 `;` / `=` / `DeclarationStops::FILE` / EOF 立即停止），不增加递归深度，整根保持 `O(n)`。
   既有非法输入（`val x < 3`、`val a.b = 1` 等）的前后诊断对照基线与 F6 受证纯函数零修改审计见 §10.4。
5. **正反例与边界见证矩阵**：预期由拟议条文独立写出，不从实现回填（完整扩展矩阵与读取侧正反例见 §10.4）：
   - 接受：`val Int.twice: Int get() = this * 2`；getter 在下一行（LF、CRLF、空行、行注释、含换行块注释）；`)` 与 `=` 间换行；
     `val <T> List<T>.lastIndex: Int get() = this.size - 1`；多段限定 receiver（Phase 1 建树）；连续两个扩展属性；独立声明入口；可见性修饰符前缀（`public`/`internal`/`private`）。
   - 拒绝：`val Int.x: Int; get() = 1`（分号阻断，`L0020`）；`val Int.x: Int`（文件末无换行，`L0020`）；`val Int.x get() = 1`（缺类型标注）；
     `val Int.x: Int get = 1`（`get` 后无括号，`L0020`）；`val Int.x: Int get\n() = 1`（`get` 与 `(` 间换行，`L0020`）；
     `val Int.x: Int\rget() = 1`（裸 CR，词法 `L0001`）；`val Int.x: Int /* get() */ = 1`（注释内 `get()` 不触发，`L0020`）；
     `val Int.x: Int get() { 1 }`（block getter 不支持）；`var Int.x: Int get() = 1`（`var` 不支持）；`val Int.x: Int get(` 未闭合回退不吞下一声明；
     `val Int?.x: Int get() = 1`（`?.` 词法为 `QuestionDot`，同 `fun Int?.f()` 在 Phase 1 报错）；`val Int ? . x: Int get() = 1` 与 `val <T> T.x: Int get() = 1`（Phase 1 建树，Phase 2 报 `L0176`/`L0164`）。
   - 互斥对照：`val x: Int = 1`、`val x = a.b`、`val s = "get()"`、`val get = 1`、`fun get()`、`x.get()`、属性名为 `get`（`val Int.get: Int get() = this`）、getter 表达式含 `get()`；
     block 内及 `class`/`interface` 体内 `val Int.x: Int get() = 1` 不触发扩展属性；用户源码合法扩展属性由 Phase 2 报 `L0176`；读取侧覆盖成员优先、未 `import` 不可见与重名歧义 `L0124`。
6. **下游同步范围**：Formatter 往返投影（F4c）新增扩展属性节点，规范输出把 getter 放同一行；独立参考差分语料（F4a/F3e）
   增加上面的正反例；Tree-sitter（F4b）同步语法或登记为已知漂移。parser F6 机器证明审计（§10.4）确认不改动任何现有受证纯函数（`declaration_kani.rs`、`borrow_result_kani.rs`、`type_ref_kani.rs` 等 0 行变更），新增顶层 `val` 前瞻与 `get(` 间隙判定作为独立纯函数，在实施 Spec 中另补对应测试/证明。

#### 评审放行清单

- [x] 规则增量已回链唯一 Guide 章节，未在多章复制互相矛盾的允许条件。
- [x] 冲突变化已由离线参考工具实测并保留原始报告；任何真正的多重推导已在条文中规定唯一消解规则。
- [x] 软词、换行与邻接谓词均未破坏既有普通 `Identifier` 或词法错误交接（R4）。
- [x] 正反例覆盖跨行（LF/CRLF/含换行块注释）、分号阻断、未闭合回退与调用方边界。
- [x] 未将离线参考工具或 Tree-sitter 提升为第二规范，未夸称有限用例为全语言证明。

### 10.3 独立评审记录（2026-12-14，未放行）

只读评审复测 Bison 结果可复现（基线与最终版 0 冲突，中间版 1 个 LALR 伪冲突），但 5 项放行清单中 2 项不通过、2 项有条件，
本项暂不进 Guide。须补齐后复评：
- Guide 15 第 9 行“属性访问始终直接对应存储字段”须同步改写，并在 Guide 05 表中写明扩展属性的 receiver、结果同受可信扩展集合约束（L0164/L0176 分界）。
- 真实 parser 没有 NL token，靠间隙换行判定；须写明“越过间隙看下一个有效 token 是否为 `get` 且紧跟 `(`”的前瞻，并在 Guide 01 补换行例外说明。
- `get` 的上下文词结论须有 parser 级证据：`val get = 1`、`fun get()`、`x.get()`、属性名为 `get`、`get` 后无括号、getter 表达式内含 `get()`。
- 矩阵补：裸 CR、空行、`get` 与 `(` 或 `)` 与 `=` 之间换行、注释/字符串中的 `get`、`val Int?.x`（现行 receiver 跟随判定含 `?`）、多段限定 receiver、`val <T> T.x`、
  文件末无换行、独立声明入口、连续两个扩展属性、class/interface 体内不触发、可见性修饰符前缀，以及读取侧成员优先/未 import/重名正反例。
- 最大风险：`val` 后新增前瞻会改变既有非法输入（如 `val x < 3`、`val a.b = 1`）的诊断与恢复区间，并影响 parser F6 已证明的纯函数假设；
  须先列出这些输入的前后诊断对照作回归基线，再决定是否改动 F6 纯函数。原始报告的稳定来源（命令与哈希）写进实施 Spec。

### 10.4 复评补齐与解析器实证基线（2026-12-17）

针对 §10.3 的 5 项未通过/有条件意见，基于现行代码树（`main@cc0149d73`、`./target/debug/kovenc check` 与 `/usr/bin/bison` GNU Bison 2.3）逐项补齐实证，待复评放行后写入 Guide 并立项实施 Spec：

1. **Guide 15 / Guide 05 / Guide 01 精确同步方案**
   - Guide 15 第 9 行：将“在本语言 v1 中不支持……属性访问始终直接对应存储字段”改写为“在用户源码中不支持……用户声明的属性访问始终直接对应存储字段；可信标准源的只读扩展属性见[可信扩展声明](../guide/05-declarations-callables.md#可信扩展声明)”，不在 Guide 15 复述允许集合。
   - Guide 05 `#可信扩展声明`：表中新增“成员种类”行（`扩展函数；无存储只读计算扩展属性 val R.name: T get() = e`），显式约定扩展属性与扩展函数共享同一 receiver 白名单、`borrow` mode（`val` 前不写 `borrow`/`inout`/`own`，若写则 Phase 1 报 `L0076`）、owned 结果约束与查找四步；用户源码声明扩展属性一律 Phase 2 报 `L0176`（primary 为 receiver 类型），可信标准源越界（如可空 receiver、裸类型参数 receiver、未列出的名义 receiver）报 `L0164`。
   - Guide 01 `## Trivia、换行与注释`：补一条例外说明——顶层 `extension_property` 在 `: type_ref` 与 `get(` 之间、`)` 与 `=` 之间允许 LF/CRLF/空行/注释作为续行，`;` 仍阻断，`get` 与 `(` 间不跨行，裸 CR 仍为 `L0001`。
2. **真实 parser 间隙换行前瞻与 `get` 上下文词实证**
   - 现行 parser（`crates/lang-frontend/src/parser/engine/block.rs`）通过 `gap_has_line_break(start, end)` 与 `file_separator_region_has_line_break()` 检查相邻有效 token 间的源字节间隙，不产生 `NL` token。扩展属性复用同一机制：解析 `: type_ref` 后跳过 trivia，检查 `current` 为 `Identifier("get")`、`peek(1)` 为 `Symbol::LeftParen` 且 `!gap_has_line_break(get.end(), lparen.start())`。
   - 现行 `./target/debug/kovenc check` 对 `get` 上下文词 6 组用例实测：
     - `fun f(): Int { val get = 1; return get }`：`rc=0`（普通变量名，扩展属性仅限顶层且不触发）。
     - `fun get(): Int = 1`：`rc=0`（普通函数名，不受影响）。
     - `class A { fun get(): Int = 1 }; fun f(x: A): Int = x.get()`：`rc=0`（普通成员调用，不受影响）。
     - `val Int.get: Int get() = this`：属性名位置的 `get` 在 `:` 前由 `parse_name_marker` 按普通 `Identifier` 消费，与 `:` 后的上下文词 `get(` 位置互不相交。
     - `val Int.x: Int get = 1`：`get` 后为 `=` 而非 `(`，不满足 `get(` 前瞻，在 `get` 处报 `L0020` 并恢复到声明边界。
     - `fun get(): Int = 1\nval Int.x: Int get() = get()`：getter 表达式由 `parse_expression_bp(0, declaration_stops)` 解析，`get()` 仍为普通调用表达式。
3. **既有非法输入前后诊断回归基线（`./target/debug/kovenc check` 实测）**

| 输入（均为顶层或块内独立验证）                                        | 现行基线诊断与恢复（`cc0149d73`）                               | 启用扩展属性前瞻后预期                                                                                                     | 是否变化及理由                                                                                                           |
| ------------------------------------------------------ | ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| 顶层 `val x < 3\nfun next(): Int = 1`                    | `L0020` at `1:7-1:8` (`<`)；`fun next()` 完整保留         | `L0020` at `1:7-1:8` (`<`)；`fun next()` 完整保留                                                                    | **零变化**：顶层 `val` 前瞻对 `Identifier <` 要求有界平衡 `<...>` 后紧跟 `.`（或 `? .`），`x < 3` 未匹配故回落普通 `parse_variable_declaration` |
| 块内 `fun f(): Unit { val x < 3 }`                       | `L0020` at `2:11-2:12` (`<`)                         | `L0020` at `2:11-2:12` (`<`)                                                                                    | **零变化**：块内不启用扩展属性分派                                                                                               |
| 顶层 `val a.b = 1\nfun next(): Int = 1`                  | `L0020` at `1:6-1:7` (`.`)；`fun next()` 完整保留         | 进入扩展属性（receiver `a`、名 `b`），缺 `:`/`get()` 在 `=` 处报 `L0020`；停在 `DeclarationStops::FILE`，`fun next()` 完整保留         | **单点有界变化（可接受）**：`val a.b` 是合法扩展属性前缀，主 `Span` 从 `.` 移至 `=`，不吞后续声明                                                  |
| 块内 `fun f(): Unit { val a.b = 1 }`                     | `L0020` at `2:10-2:11` (`.`) + `L0080`               | `L0020` at `2:10-2:11` (`.`) + `L0080`                                                                          | **零变化**：块内不启用扩展属性分派                                                                                               |
| 顶层 `val Int?.x: Int get() = 1`                         | `L0020` at `1:8-1:10` (`?.` 为 `Symbol::QuestionDot`) | 与现行 `fun Int?.f(): Unit {}`（`L0010`/`L0017`）同机制：`?.` 不拆分为 `?` + `.`，保持 Phase 1 报错（`L0020` at `?.`）              | **零变化**：不改词法器                                                                                                     |
| 顶层 `val Int ? . x: Int get() = 1`                      | `L0020` at `1:9-1:10` (`?`)                          | Phase 1 按可空 receiver 建树，Phase 2 报 `L0176`（用户源码）或 `L0164`（可信源码），与实测 `fun Int ? . f()`（`L0176` at `1:5-1:10`）完全一致 | **与 `fun` 对齐**                                                                                                    |
| `class A` / `interface I` 内 `val Int.x: Int get() = 1` | `L0077` (`val`) + `L0020` (`.`)                      | `L0077` (`val`) + `L0020` (`.`)                                                                                 | **零变化**：`class.rs` 不启用扩展属性分派                                                                                      |
| 顶层 `val Int.a: Int\rget() = 1`（裸 CR）                   | `L0020` (`.`) + 词法 `L0001` at `1:15-1:16` (`\r`)     | 词法 `L0001` at `1:15-1:16` 保留；裸 CR 不作为合法换行，触发缺失 getter 恢复                                                        | 词法错误交接（R4）保持不变                                                                                                    |

4. **F6 已证明纯函数零修改审计**
   - 核查 `crates/lang-frontend/src/parser/engine/` 下全部相关 Kani 证明文件：`declaration_kani.rs`（`const_val_recovery_action`、`function_form_dispatch`、`is_parameter_mode_follow_kind`、`value_param_type_action`、`value_param_default_emits_diagnostic`、`declaration_tail_emits_unexpected_trailing`）、`borrow_result_kani.rs`（`is_extension_receiver_follow_kind`、`is_extension_receiver_head_kind`）、`type_ref_kani.rs`（`is_extension_receiver_dot_stop`）及 `file.rs` 修饰符状态机。
   - **结论**：扩展属性顶层 `val` 前瞻与 `get(` 间隙判定均作为新增独立纯函数实现，**不修改上述任何既有 F6 受证纯函数**，既有 Kani/Lean 证明假设 100% 保持不变；实施 Spec 只需为新增纯函数补充独立单测（及按需新增 F6 切片）。
5. **离线 Bison 报告可复现来源与 SHA-256（产物保留于本地 `.local-artifacts/f5-ext-prop/`，不入库）**
   - 复现工具与命令：`/usr/bin/bison -v -o .local-artifacts/f5-ext-prop/<name>.tab.c .local-artifacts/f5-ext-prop/<name>.y`（`bison (GNU Bison) 2.3`，macOS AArch64），两者均返回 `exit 0`、`stderr` 为空（0 shift/reduce，0 reduce/reduce）。
   - `baseline.y` SHA-256：`d6ccebc1e255993d64314e4d225a0f3951d71cc192630a38a45103531e69d0b1`；`baseline.output` SHA-256：`dec7ddbba0a3a0fb099cc1a921dac8521aa769765075874a1702199b043ed911`。
   - `ext_prop_final.y` SHA-256：`4ead3f9eab4f1b90c8ecf7e2f277e9247b8de20485f6ab5233228241b162037e`；`ext_prop_final.output` SHA-256：`7a18cbec4937363e9d7cb849064d7b779dc9288d15f92e0cfb8c7403e2812856`。
   - 实施 Spec 立项时将上述命令与哈希原样载入验收条款。

**复评放行记录（2026-12-18）**：用户评审放行 §10.2 / §10.4 扩展属性 F5 表面语法门禁，已由 Guide v0.94 启用（[v0.94 启用账本](../archive/migrations/v0.94-enablement.md)）。
