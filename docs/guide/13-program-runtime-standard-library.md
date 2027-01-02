# Koven v0.111：程序入口、Runtime 与标准库

> **性质**：规范性语言规范 · **状态**：current（v0.111） · **读取时机**：实现或评审 main、project、String、Rc、IO、并发或标准库边界时 · **唯一真源**：本页

本页是现行 Koven v0.111 规范的一部分。规则正文优先于示例；未在本页定义的相邻概念通过链接转交给对应领域页面。

## 线程、Channel 与 Move Closure

```kotlin
import koven.concurrent.*

val worker: Thread<Int> = thread(move { compute() })
val result: Int = worker.join()

val (sender, receiver) = channel<String>()
val producer = thread(move { sender.send("hi") })
val text: String? = receiver.receive()
```

v1 提供受限线程：只转移所有权，没有共享内存。

- **名称来源**（v0.65）：`thread`、`channel`、`Thread`、`Channel`、`Sender`、`Receiver` 由标准 package
  `koven.concurrent` 提供，须显式 exact 或 wildcard import，不属于内建环境。`join`、`send`、`clone`、
  `receive` 是对应类型的成员，取得值后无需另行 import。

- **创建**：`fun <T : Transferable> thread(own body: move () -> T): Thread<T>`，要求 `T` 满足 `Transferable`，
  body 的全部捕获满足 `Transferable`（判定见[所有权规则](10-ownership-borrowing-drop.md)）。函数类型的
  `move` 前缀表示只接受不含借用捕获的闭包，调用点必须显式使用 `move` closure。创建失败时按
  [Abort 输出合同](09-nullability-errors.md#abort-输出合同) abort。
- **join**：`fun <T> Thread<T>.join(): T` 消费 handle，阻塞到 body 返回并交付其结果。
- **隐式 join**：`Thread<T>` 尚未 join 就被析构时，析构过程阻塞到该线程结束，并析构其结果。
  `Thread<T>` 是[资源类型](10-ownership-borrowing-drop.md)（v0.71）：未 join 的句柄在词法作用域结束时按声明
  逆序隐式 join，不在最后一次使用后提前析构。
  v1 不提供 detach。因此函数返回时，它创建并仍持有的线程都已结束。
- **channel**：`fun <T> channel(): Channel<T>`，其中
  `value class Channel<T>(val sender: Sender<T>, val receiver: Receiver<T>)`，通常按名解构使用。
  channel 无容量上限，`send` 不阻塞。
  - `Sender<T>.send(own value: T): Boolean`：接收端已析构时返回 `false` 并析构 `value`；
  - `Sender<T>.clone(): Sender<T>`：显式复制发送端，形成多生产者；
  - `Receiver<T>.receive(): T?`：阻塞到收到值；全部发送端都已析构且队列为空时返回 `null`。当 `T` 本身为可空类型 `U?` 时，结果类型扁平化为 `U?`（不形成非法 `U??`）；若调用方需区分发送的 `null` 与通道关闭，应使用自定义 `enum` 包装载荷；
  - `Receiver<T>` 不可复制。`T` 满足 `Transferable` 时，`Sender<T>` 与 `Receiver<T>` 满足
    `Transferable`；`Thread<T>` 不满足。
  - **端点析构轨道**：`Sender<T>` 与 `Receiver<T>` 端点本身是**非资源 MoveOnly 值**（不归入
    `Thread<T>` 的词法资源轨道，见[双轨析构策略](10-ownership-borrowing-drop.md#双轨析构策略纯内存与资源类型)），
    按最后一次使用后关闭，避免同作用域持有 `Sender` 的线程循环 `receive()` 等待 `null` 时死锁；
    接收端析构时仍按入队顺序析构队列中尚未消费的元素（不因此将端点本身提升为词法资源）。
- **可见性**：`join` 返回时，线程中的全部写入对调用者可见；`send` 之前的写入，对收到该值的
  `receive` 之后可见。
- 任何线程中的 abort 都终止整个进程。`Shareable`、共享/别名原语、`Mutex`、原子类型、
  scoped 借用线程、线程池与完整的多线程借用数据流分析属于 v2。
- v1/v2 不定义协程；`async` / `await`、`Future`、执行器与具体 lowering 均属于 v3 设计范围，
  不能从保留字或线程 API 推断现行语义。

## IO 与网络

v1 的文件与网络 IO 采用同步阻塞模型；本版启用下文标准同步 IO 表面与[网络 owner、TCP 流、UDP 与主机名解析](#网络-owner-与-kovennet)及其中每次调用的超时，不定义组播与广播、取消、文件 IO 超时、异步 IO 或协程。文件读取必须显式传入上限并处理 Result；标准库调用遵守普通名称、类型及所有权规则。

## 程序入口与共享所有权

### Conventional `main`

`main` 不是关键字，也不获得新的名称解析优先级。公开单文件 `kovenc build/run` 在调用者没有显式传入 `--entry` 时，只在该源码文件所属 package 中、由该文件声明的顶层值命名空间里选择名为 `main` 的具名函数；import 或标准库中的同名函数不是候选。合法conventional entry 只有以下四个完整单态签名：

```kotlin
fun main(): Unit { ... }
fun main(args: Array<String>): Unit { ... }
fun main(): Result<Unit, E> { ... }
fun main(args: Array<String>): Result<Unit, E> { ... }
```

- entry 必须是顶层、非泛型、非 member 的具名函数，返回类型精确为 `Unit`，或 `Result<Unit, E>`
  且 `E` 是满足 [`Display`](03-types-generics.md#值语义能力) 的具体类型（不能是类型参数）。参数名称
  不参与签名匹配；一个参数的形式使用默认 `Borrow`，不能写 `own` 或 `inout`。返回类型不参与
  “两个合法形状同时存在”的判定：零参数与参数化各算一种形状。
- 省略 `--entry` 时，零个合法候选、存在同名但签名非法的候选，或两个合法形状同时存在，
  分别形成稳定的 missing、invalid-shape 或 ambiguous entry selection failure。它们属于构建
  操作错误，不分配语言诊断码，也不得被伪装成 Parser/type diagnostic。
- 显式 `--entry <name>` 使用 `() -> Unit` 或 `() -> Result<Unit, E>` 契约，并完全关闭
  conventional lookup；它只选择该文件声明、满足该形状的顶层函数，包括名为 `main` 的函数。
  文件内 `private` 候选保持可选；不复用 project 的 public/internal 筛选来缩窄单文件入口。
- `main(args)` 收到不含可执行文件名的命令行参数，保持原顺序。native wrapper 拥有新建的 `Array<String>`，在 entry 调用期间建立 Borrow，并在返回后按逆序析构；源平台参数不能转换为合法 UTF-8 时，在调用 Koven entry 前形成 operational failure，不以替换字符静默改写；该预检不检查 argv[0]，原始 argv[0] 与当前工作目录经[进程调用名与工作目录](#进程调用名与工作目录)查询。
- 退出码：返回 `Unit` 或 `Ok(Unit)` 时为 `0`。返回 `Err(e)` 时，先写出未写出的标准输出，再向 stderr 写 `error: ` 加 `e.toString()` 加换行，然后析构 `e`，退出码为 `1`；写 stderr 失败时忽略。`error()`/abort 按 [Abort 输出合同](09-nullability-errors.md#abort-输出合同) 以 SIGABRT 终止。
  链接失败和启动失败沿用既有边界。v1 不允许 `main` 返回整数、`Nothing` 或异步结果，
  也不定义多个 package 的全局 main 搜索；主动结束进程用下面的 `exitProcess`。

### 进程退出 `koven.system.exitProcess`

`koven.system` 提供 `fun exitProcess(status: Int): Nothing`（v0.90）、只读的 [`getenv`](#标准流信息与环境变量)（v0.107）、[`invocationName`、`currentDirectory`](#进程调用名与工作目录)（v0.109）与[子进程 `Process`](#子进程-process)（v0.111），均须显式 import（如 `import koven.system.exitProcess`），不自动进入内建环境。

- 调用立即结束整个进程，可在任意线程调用，结果类型 `Nothing`，不返回。
- 不运行任何 Koven 析构或 `deinit`，不隐式 join 其他线程（与 abort 相同；线程一节“函数返回时线程都已结束”只约束正常返回），不关闭用户资源，也不额外刷新输出；本库标准输出无库缓冲，已写出的字节不受影响。这不等于句柄泄漏：  进程结束后描述符与内存由操作系统回收。
- `status` 可为任意 `Int`。在现行 Linux 与 macOS 宿主上，父进程经普通等待接口观察到的退出码为 `status` 的低 8 位；不承诺其他宿主。`kovenc run` 透传该退出码。
- `kovenc test` 中，测试执行期间调用 `exitProcess` 记为 `exited`（失败），无论 `status` 为何：`exitProcess(0)` 不记为
  passed，非零退出也不记为 returned-error，见[测试进程与报告](#测试进程与报告)。

`main(args)` 必须使用一般 `String` runtime 与真实 `Array<String>` owner；不得用 literal-only String、Rust `String` 或宿主指针替代该 ABI。

单文件调用形式为：

```text
kovenc build <source.ko> [--source-root <dir>] [--entry <name>] -o <executable>
kovenc run <source.ko> [--source-root <dir>] [--entry <name>] [-- <program-arg>...]
```

source set、package/path 与可选 root 的唯一规则见[单文件输入](02-names-files-packages.md#单文件输入与共同名称解析)。入口选择差异仅属于 driver 合同；一旦选中同一声明，且实际源码集合与环境等价，后续检查、所有权与代码生成必须一致，不能借入口模式改变语言语义或丢失已有接受能力。

### `Rc<T>` 的共享所有权契约

普通 Borrow 仍是共享读取的默认方案；只有一个值必须在多个独立 owner 的生命周期中存活时才使用 `Rc<T>`。`Rc` 是由 `TypeEnvironment` 显式绑定的 intrinsic type constructor，不按源码拼写识别；源码同名 class 不取得任何 intrinsic 行为。

- `Rc(value)` / `Rc<T>(value)` 只有一个稳定名称为 `value` 的 `Value T` 参数。类型实参沿用
  [受控 Expected-Result 推导](11-copyability-layout-construction.md#类型实参与受控-expected-result-推导)的
  “全部显式或完全省略”与精确推导规则；构造把 operand 复制或移动进单次 heap
  allocation 内的共享 owner payload，并建立初始 strong count `1`。
- `Rc<T>` 自身始终是 `MoveOnly`，即使 `T: Copyable` 也不满足 `Copyable`。普通赋值、返回和
  Value 交付移动 handle，不增加计数；禁止把 retain 隐藏在赋值或参数传递中。
- `owner.share()` 是唯一公开的 strong-owner 分叉操作。它以 shared Borrow 使用 receiver，
  不消费或修改 payload，返回指向同一 control block 的新 `Rc<T>`，并把非原子 strong count
  增加一次。它不是用户可覆盖的一般 member，也不能由同名源码函数冒充；计数溢出必须在
  写回前 abort，不能环绕。
- `owner.value` 是 compiler-bound、只读的 payload place。它建立受 owner 生命周期约束的
  shared Borrow；不能成为 `&` 实参、赋值目标或 MoveOnly 的 owned 读取来源。若 `T` 满足
  `Copyable`，既有 Copyable 规则可以从该 shared place 产生普通副本，但不因此复制 `Rc`
  handle。v1 不提供 `getMut`、interior mutability 或从共享 payload 移出值的后门。
- 每个 live `Rc` handle 在自己的 ASAP drop point 自动递减 strong count；归零的 handle 按
  `T` 的递归 drop glue 精确析构一次 payload，再释放整个 control block。用户不可调用
  `retain()`、`release()`，也不可读取或修改计数。
- `Rc<T>` 对所有 `T` 恒不满足
  [`Transferable`](10-ownership-borrowing-drop.md#transferable)。v1 不引入
  `Arc<T>`、`Shareable`、`Weak<T>` 或跨线程共享；strong cycle 因而可能不释放，避免环必须由
  程序数据模型承担，后续版本在定义 `Weak` 前不得声称已解决 cycle。

`share()` 和 `value` 是 Rc intrinsic surface，只为封闭 Rc frontend/runtime，不等价于提前实现一般instance receiver、属性 getter 或 operator overloading。typed 产物必须发布稳定 intrinsic operation identity、receiver/payload 类型和 Borrow/Value effect；所有权阶段消费这些 facts，backend 不得按成员名称字符串重新推导语义。

### Arena/Handle 的边界

Arena 是对 Rc 的互补方案而不是别名：它适合 AST、IR 等整批同生命周期对象图，以一个 arena owner 持有全部对象，引用使用 handle/index，arena 析构时批量释放，从而避免逐边 retain。但是源语言若要安全暴露 `Arena<T>`，必须先定义 handle 与特定 arena 实例绑定的 identity、跨 callable 逃逸和 arena 析构后的失效规则。v1 当前没有足够的生命周期参数或 generative identity 表达这些约束，因此现行标准库不发布 `Arena` API，也不授权用无检查裸指针实现。编译器内部 Rust arena 不受此源语言 API 门禁影响。

## `String`

### 值、所有权与 UTF-8 不变量

`String` 继续使用 `TypeEnvironment` 显式绑定的 builtin identity，不由源码名称或 LLVM 布局识别。它表示一段不可变、长度明确且始终合法的 UTF-8 字节序列；内容允许为空，也允许包含U+0000，对外语义不依赖 NUL 终止。

- `String` 始终是 `MoveOnly` 且满足 `Transferable`，不满足 `Copyable`。赋值、返回、Value
  delivery 与 move closure capture 转移唯一 owner；它们不得隐式复制字节、retain 或建立共享
  control block。默认 Borrow 参数只在调用期间读取同一值。
- 普通无 interpolation 的 String literal 是一般 `String` 表达式，不再只对 `println`/`error`
  生效。实现可以让不可变 literal 引用静态只读字节，也可以在不改变可观察语义时消除临时
  allocation；SSA 类型、MoveOnly 状态与 drop obligation 仍必须与动态 String 保持同一契约。
- 动态 String 的 live owner 在既有 ASAP drop point 释放自己拥有的存储。静态 literal 不得被
  `free`；动态 owner 必须精确释放一次。具体 provenance/layout 由 String runtime ABI ADR
  决定，frontend 不发布 pointer、capacity 或 allocator 事实。
- `String?` 遵守一般 nullable 类型规则，但 pointer-like nullable lowering 不适用于 String 的内联
  runtime value；`String?` native ABI 继续等待独立 inline-nullable 设计。

### 封闭的最小操作

String 的既有核心操作如下；本版新增表面见[文本字节与严格解析](#文本字节与严格解析)：

- `left + right` 在左到右各求值一次后，以同步 shared-read 方式读取两个 `String` operand，
  产生内容为精确字节拼接的新 `String` owner；不消费具名 operand。长度加法、目标布局或
  allocation size 无法表示时在发布部分结果前 abort。
- `text.clone(): String` 是仅绑定 builtin String identity 的零参数、零类型实参 intrinsic。
  receiver 以调用期 shared `Borrow` 求值一次，不消费或修改源；源 owner 在调用后仍可用。
  结果包含完全相同的 UTF-8 字节，是参与普通 ASAP drop 的独立新 String owner；非空结果
  深拷贝到独立缓冲区，即使源来自静态 literal 也不与它共享 owner 或 buffer。空串结果可
  使用 canonical empty storage，但仍有独立的逻辑 owner obligation。
  clone 不执行 retain、不建立共享 control block，不改变 String 的 MoveOnly/Transferable。
  String 元素 place（例如 `list[0]`）可以作为 receiver，元素 owner 留在容器中。
  `String?` 必须先按既有规则获得非空 receiver，不新增 nullable clone 特例；其他 builtin、
  容器、Box、Rc、用户类型不因此获得 clone 能力。普通源码同名 member 仍按其自身契约处理，
  不能冒充此 intrinsic。显式 clone 不触发隐式 Copyable 大值复制警告，不是 const 操作。
- `==` / `!=` 比较 UTF-8 字节长度和全部内容，不执行 Unicode normalization、locale folding
  或 grapheme 处理。由于所有 String 均满足 UTF-8 不变量，字节相等与 Unicode scalar 序列
  相等一致。
- String 可以存入局部变量、作为普通 Value/默认 Borrow 参数、从函数返回、进入 closure
  capture，以及作为已经支持 drop glue 的 aggregate、enum、`Rc` 和顺序容器元素。现有
  ownership、loan、单态化和容器 relocation 规则不获得 String 特例。
- 标准 `println(value: String): Unit` 对任意 String Borrow 写出内容的全部字节，再写一个 ASCII LF；内容中的 U+0000 不截断。正文与 LF 作为一次写出提交，不分成两次。
  写出期间是否会夹入其他线程的输出由宿主系统决定：读端来不及取走的管道或终端、较长的行，以及系统只接受部分字节后的续写，都不保证连续。零进展或不可恢复的 stdout 失败沿用现有 abort 边界。
- 标准 `error(message: String): Nothing` 必须先按普通求值/借用规则形成 message，再进入既有
  abort effect；输出与失败边界遵守 [Abort 输出合同](09-nullability-errors.md#abort-输出合同)。

除[内建只读成员](05-declarations-callables.md#内建只读成员)与下文明确启用的文本表面（包括仅经 `buildString` 作用域受控提供的 `StringBuilder`，用户不可直接构造，L0143）外，不发布任意索引、通用可变 buffer、用户构造器、intern 或隐式共享。Display 与字符串插值沿用 [Guide03](03-types-generics.md#值语义能力) 和[Guide04](04-expressions-operators.md) 的已启用规则；实现不足必须明确拒绝，不能用旧禁令取消规范。

### 运行时和编译阶段边界

- frontend 只发布 builtin String identity、plain-literal bytes、既有 binary/call identity、稳定
  String clone operation identity、receiver 类型及 Borrow/Value effect、Copyable/Transferable
  与 ownership facts。SSA 必须使用专用 String owner/type/operation，LLVM
  不得按源码拼写或把 Rust/C 字符串对象直接塞入 Koven value。
- runtime 的字节指针、长度、存储 provenance、drop glue、concat、clone、equality 与 stdout adapter
  必须由 [ADR-0018](../adr/accepted/0018-string-owner-runtime-abi.md) 与其
  [clone 增量 ADR-0027](../adr/accepted/0027-explicit-string-clone-abi.md) 统一；内部 ABI 不承诺公共 C FFI 稳定性，也不得要求新增 workspace crate。
- 所有创建边界都必须保证合法 UTF-8。plain literal 由 Lexer/decoder 保证，concat 由两个合法
  operand 闭包保证；argv 入口必须在创建 Koven String 前验证宿主参数，失败作为
  operational failure，不使用替换字符。
- runtime 必须使用真实 target `DataLayout` 和集中分配/abort 边界。不得以 host `usize`、
  `std::string::String` 布局或目标 C `char *` 的偶然表示代替 target-independent SSA 契约。

## Project 与 Process Entry

### Project Mode 与 Entry Selector

公开 project mode 使用与单文件位置参数不可混淆的固定形式：

```text
kovenc build --project <project.toml> --entry <qualified-name> -o <executable>
kovenc run --project <project.toml> --entry <qualified-name> [-- <program-arg>...]
```

- `<project.toml>` 必须显式提供并遵守
  [project source-set loader](../adr/accepted/0022-minimal-project-manifest-source-discovery.md)；CLI
  不从 cwd、源码路径或祖先目录
  搜索 manifest，也不按参数是文件还是目录猜测模式。现有 `build/run <source.ko> ...` 单文件
  形式保留；其 source set/import/root 遵守[单文件 Unit 规则](02-names-files-packages.md#单文件输入与共同名称解析)，
  入口选择继续遵守本页的 [conventional `main`](#conventional-main) 兼容合同。
- project mode 强制 `--entry`，不扫描整个 unit 寻找 `main`，不读取 manifest target/entry
  默认值，也不猜默认 package。`main` 在 project mode 仍只是普通函数名。
- selector 是一个或多个点分 Koven Identifier：最后一段是顶层函数名，之前各段是绝对 package；
  单段 selector 精确表示默认 package 的函数。它不经过当前文件 import，不接受 alias、wildcard、
  root identity、logical file path、类型 member 或 overload signature 文本。不能按该 grammar
  解析的 selector 是 CLI usage error，不进入 package lookup。
- selector 在完整、validated compilation unit 的 package/declaration index 上解析。entry 必须属于所选根项目，是
  有 body、顶层、非泛型的 `public` 或 `internal` 具名函数；顶层 `private` 只具有 source-unit identity，
  不能由 project selector 绕过可见性或用文件路径消歧。

### Process Shape 与选择失败

project selector 允许与 conventional main 相同的 process shape：

```kotlin
fun start(): Unit { ... }
fun start(args: Array<String>): Unit { ... }
fun start(): Result<Unit, E> { ... }
fun start(args: Array<String>): Result<Unit, E> { ... }
```

- 零参数与参数化 shape 精确复用 [conventional `main`](#conventional-main) 与
  [参数化 process entry bridge](../adr/accepted/0019-parameterized-process-entry-bridge.md)：返回
  `Unit` 或 `Result<Unit, E>`，参数化形式只有一个默认/shared
  Borrow `Array<String>` 参数；参数名不参与匹配。generic、`own`/`inout`、其他参数或返回类型
  都不是合法 process entry。
- 先按 selector 找到目标 package 的同名 declaration/overload set，再过滤可见、合法 shape。
  不存在目标、只有 private 目标、存在目标但没有合法 shape、存在多个合法 shape 分别形成
  missing、inaccessible、invalid-shape、ambiguous project-entry operational failure。一个合法
  shape 与任意数量非法 overload 共存时选择该唯一合法 shape。
- 这些失败不分配 `Ldddd`。所有 source/package/import/name/type/ownership 诊断必须先完成并按
  unit 规则发布；只有 validated unit 才进行 entry selection。CLI 把选中的 `DeclarationId` 和
  process shape 交给 codegen，SSA/LLVM/linker 不按字符串重新查找。
- project 显式 selector 支持两个 process shape；这不改变单文件显式 `--entry <name>` 的
  零参数-only 兼容契约。`kovenc run -- ...` 的 argv 排除 executable name、UTF-8 预检、顺序、
  Borrow Array/String owner 与析构继续精确复用 [conventional `main`](#conventional-main) 的
  argv bridge。

### 产物、失败原子性与阶段边界

- `build` 仍要求显式 `-o` 并拒绝已经存在的最终路径；object 和 linker output 使用输出目录内
  的唯一临时路径，只有 codegen、link 与最终 no-clobber commit 全部成功才发布 executable。
  manifest、任一 source、object、临时 executable 与 final 不能重合。失败清理本次临时产物，
  不删除/覆盖调用者已有文件。`run` 继续使用进程拥有的临时目录并在
  子进程结束后清理。
- 最终调试产物按 [ADR-0035](../adr/accepted/0035-final-debug-artifact-publication.md)：macOS
  默认 build 交付 executable 及追加 `.dSYM` 后缀的匹配调试包；Linux 保留 ELF 源码行表。
  已有任一最终路径（含悬空符号链接）均拒绝，发布不得覆盖他人产物。
  调试包先发布、executable 最后发布，两者均就绪才成功。若调试包已发布而 executable
  发布失败，返回 operational error 并报告遗留调试包位置，允许该部分产物保留。
  不递归删除可能被外部替换的公开目录；私有临时产物仍清理，清理失败明确报告。
  此为失败清理的明确例外，不将双路径发布宣称为单一原子事务。
- manifest/provider、entry/link/launch/cleanup failure 是具体 operational error；frontend
  diagnostics 继续遵守 human/JSON Lines 选择，项目错误不得伪造成语言 diagnostic。成功 build
  stdout/stderr 为空；run 继续转发程序 stdout/stderr。程序结束后 `kovenc run` 以子进程的退出
  状态结束：子进程以退出码 n 正常退出时 `run` 也以 n 退出，被信号终止时以 `128 + 信号编号`
  退出；构建失败使用既有的 operational/diagnostic 退出码，不与上述取值混用。
- project source-set loader 产生 base source set，跨文件名称/类型/所有权分析形成 validated unit，
  compilation-unit native lowering 生成单 object；不得用拼接源码、逐文件 object 或单文件
  bootstrap 循环替代该链。

### 只检查与帮助

```text
kovenc check <source.ko> [--source-root <dir>]
kovenc check --project <project.toml>
kovenc help | --help | -h
```

- `check` 使用与对应 `build` 相同的 source set、名称、类型、最终类型准入与所有权检查，
  不选择入口、不生成 object、不链接，也不写任何文件；诊断按 `--message-format` 以与 `build`
  相同的 human/JSON Lines 形式写 stderr。
- `check` 退出码：无诊断为 `0`，存在 frontend 诊断为 `1`，usage 或 operational 错误为 `2`。
  单文件与 project 的 `build`/`run` 遇到 frontend 诊断同样以 `1` 结束。
- `help`、`--help`、`-h` 把完整命令用法写到 stdout 并以 `0` 结束。

项目还可声明 [本地源码依赖与 workspace](../adr/accepted/0046-local-source-modules.md)。`check --workspace <project.toml>` 逐成员检查各自闭包；加 `--member <name>` 只检查一个成员。`build/run --workspace <project.toml> --member <name>` 针对该成员，后续参数同 project 模式。一次 build 只为选定成员生成一个可执行文件。远程包、版本求解、lockfile 和分别编译的 ABI 留待后续合同。

## 标准所有权原语与字符串分层

### 标准原子所有权原语

为了支持所有权安全流转与链表、状态机等数据结构的高效在位更新，标准库顶层提供经编译器特判的原子置换原语（见[所有权、借用与析构规则](10-ownership-borrowing-drop.md)）：

```kotlin
fun <T> replace(inout place: T, own new: T): T
fun <T> swap(inout a: T, inout b: T): Unit
```

- `replace(&place, new)`（现行前端仅接受位置实参）：在独占借用保护下，原子将 `new` 存入 `place` 并以 owned 值返回原有旧值，完全避免未初始化空洞；
  返回类型只写 `T`，`own` 是参数模式，不是返回类型修饰符；
- `swap(&a, &b)`（现行前端仅接受位置实参）：在两个互不重叠的可变借用之间原子交换值。

### 静态字符串类型的延后边界

普通字符串字面量与动态字符串统一具有 builtin `String` 类型和唯一 owner obligation，均为 MoveOnly 且满足 Transferable。引用静态只读字节是[String runtime ABI](../adr/accepted/0018-string-owner-runtime-abi.md) 的存储优化：静态字节可随进程存活且不执行 `free`，但 String 值仍遵守普通 owner 生命周期，不因此满足 `Copyable`。需要保留源并取得独立 owner 时使用上文[封闭操作](#封闭的最小操作)定义的 `String.clone()`；`println` / `error` 继续借用 String。独立静态 `Str` 与 Str→String 转换继续延后，不得从后续切片设计或底层静态字节表示推导已启用的类型、ABI 或能力。

---

## 受控底层能力的边界

v1 的用户源码中没有 `unsafe`、`extern` 与裸指针；标准库如何借助 runtime 实现属于实现细节，不是语言承诺。原 `extern "C"`、`RawPtr<T>` 与 `unsafe { }` 草图移至[unsafe 与 FFI 边界候选](../proposals/unsafe-and-ffi-boundary.md)，属于 v2 评审范围。

## 文本字节与严格解析

文本函数、TextError、ParseError 与 String、Char 扩展由 `koven.text` 显式导入；File、Directory、Path、stdin/stdout/stderr、IoError、IoErrorKind、IoErrorReason、DirectoryEntry、DirectoryEntryKind 由 `koven.io` 显式导入。
这些名称不新增关键字，也不绕过标准源码的可信身份与普通可见性。

默认参数为 Borrow；表中所有 String、Array 返回值都是独立 owner，不借用 receiver 的存储。
采用 UTF-8 **字节偏移**，避免把 Unicode scalar、字节和用户感知字符混为同一种索引。
外部字节转为 String 时严格解码；不替换非法序列、不正规化、不做 locale 处理。

| 公开接口 | 合同 |
|---|---|
| `text.byteLength(): Int` | UTF-8 字节数，范围为 0 至 2147483647；创建超额按下文入口规则失败 |
| `text.toBytes(): Array<UByte>` | 精确复制全部字节，包括 U+0000；源仍有效 |
| `decodeUtf8(bytes: Array<UByte>): Result<String, TextError>` | 验完整 UTF-8；首个非法字节偏移随错误返回；成功复制为新 String |
| `text.sliceBytes(start: Int, end: Int): Result<String, TextError>` | 半开区间；0≤start≤end≤byteLength 且两端均在 scalar 边界；空区间有效 |
| `text.split(separator: String): Result<Array<String>, TextError>` | 精确字节分隔、保留空字段；空分隔符报错，不提供隐式逐字符模式 |
| `text.lines(): Array<String>` | LF 分行，紧邻 LF 的 CR 一并移除；其他 CR 保留；空输入无行，末尾换行不额外产空行 |
| `parseLong(text: String): Result<Long, ParseError>` | 十进制 ASCII，可选一个正负号，至少一位；不 trim、不接收分隔符／Unicode 数字；越界返回错误 |
| `parseInt(text: String): Result<Int, ParseError>`（v0.62） | 词法与错误分类同 `parseLong`，值域为 Int |
| `text.startsWith(prefix: String): Boolean`、`text.endsWith(suffix: String): Boolean`（v0.62） | 精确 UTF-8 字节前缀／后缀；空模式为 true |
| `text.contains(needle: String): Boolean`（v0.62） | 精确字节子串；空模式为 true |
| `text.indexOfBytes(needle: String): Int`（v0.62） | 首个匹配的字节偏移，未找到为 -1，空模式为 0；偏移总在 scalar 边界，可直接用于 `sliceBytes` |
| `text.trim(): String`、`text.trimStart(): String`、`text.trimEnd(): String`（v0.67） | 去掉两端／开头／结尾连续的空白 scalar，空白集合同 Kotlin `Char.isWhitespace`：U+0009–000D、U+001C–0020、U+00A0、U+1680、U+2000–200A、U+2028、U+2029、U+202F、U+205F、U+3000；返回复制的新 String，源仍有效；全为空白时得空串 |
| `Char.isWhitespace(): Boolean`（v0.102） | `koven.text` 的 [`borrow` 可信扩展](05-declarations-callables.md#可信扩展声明)，显式导入后以 `c.isWhitespace()` 调用。当且仅当该 scalar 属于上行 `trim` 的空白集合时返回 true，与 locale 无关。U+001C 与 U+00A0 为 true，U+0085 为 false |
| `text.toCharArray(): Array<Char>`（v0.68） | 按 UTF-8 逐个解码为 Unicode scalar，每个 scalar 恰好一个 `Char`（不同于 Kotlin 的 UTF-16 单元）；返回独立复制的数组，改写元素不影响源；空串得空数组 |

`buildString(body: (inout StringBuilder) -> Unit): String`（v0.69）以空的 `StringBuilder` 调用 `body`，
结束后返回其内容的独立 String。`StringBuilder` 是 `koven.text` 声明的 move-only class：用户代码可在签名中
写出该类型并以 `inout` 转交，但不能构造它（L0143）、不能读取其存储；因此其内容始终是合法 UTF-8。

| `StringBuilder` 成员（v0.69） | 合同 |
|---|---|
| `append(text: String): Unit` | 追加 `text` 的全部 UTF-8 字节 |
| `append(value: Boolean): Unit`、`append(value: Char): Unit`、`append(value: Byte/Short/Int/Long/UByte/UShort/UInt/ULong/Float/Double): Unit` | 追加 `"${value}"` 的文本 |
| `appendLine(): Unit`、`appendLine(text: String): Unit` | 追加一个 ASCII LF，或先追加 `text` 再追加 LF |
| `byteLength(): Int`、`isEmpty(): Boolean`、`isNotEmpty(): Boolean` | 当前内容的 UTF-8 字节数及判空／判非空 |
| `clear(): Unit` | 清空内容，之后可继续追加 |
| `toString(): String` | 返回当前内容的独立复制，之后的追加不影响已返回的 String |

`ParseError` 为 InvalidDigit(offset)、MissingDigits、OutOfRange。偏移均从 0 开始计字节。
`InvalidUtf8(offset)` 指向第一个无法完整解码的 UTF-8 序列的起始字节：
`41 E2 28 A1` 与截断的 `41 E2 82` 均返回 1；孤立 continuation byte 指向自身。
`TextError` 与 `ParseError` 均实现预声明接口 `Display`（因此可直接作为 `main(): Result<Unit, E>` 的错误类型），`toString()` 分别返回确定性的可读诊断文本（如 `"invalid UTF-8 at byte <offset>"`、`"invalid byte range"`、`"byte offset is not on a scalar boundary"`、`"separator must not be empty"` 及 `"invalid digit at byte <offset>"`、`"missing digits"`、`"integer out of range"`）。
`parseLong` 先验证完整词法形状，再检查范围：空串及单独 `+`/`-` 为 MissingDigits，
其他非法字符返回首个 InvalidDigit 的字节偏移；只有词法合法的数字才可能 OutOfRange。
因此 `9223372036854775808x` 返回 InvalidDigit(19)，`x` 返回 InvalidDigit(0)。

Long 的十进制格式化复用既有 Display 合同，不新增竞争的格式化协议。
`lines`／`split`／解析业务循环优先写在 Koven；只有所需存储读取及 UTF-8 检验边界进入受控 runtime。

分配失败仍遵循现行 Abort 合同，不声称 Result 能恢复 OOM。外部长度先验 Int 上限；
已经存在的 String owner 不得因本建议被悄悄截断。实现必须在所有 String 创建边界检查上限；内部长度继续使用 target usize，不以缩窄 ABI 或截断代替检查。

### String 长度与可恢复连接

所有 live String 的 UTF-8 字节数不超过 Int.MAX_VALUE（2147483647），保留 target usize 内部布局。字面量超限是编译诊断（`L0168`）；argv 超限是在进入 main 前的 operational failure；有显式上限的 IO超限返回 LimitExceeded；动态 `+` 超限在发布结果前 Abort。不能仅在 byteLength 处截断或转换。`text.checkedPlus(other: String): String?` 以调用期 shared Borrow 各求值一次、保持两输入 owner，返回精确拼接的新独立 String owner；仅长度超限返回 null，分配失败仍 Abort，不承诺恢复 OOM。成功结果与 `+` 的内容和所有权一致。该表面不增加 Result 连接或 TextError.LengthExceeded。插值的拼接与其他无 Result 的动态 String 创建同样遵守上限；可恢复拼接使用 checkedPlus。Path.join 若结果长度超限返回分类 LimitExceeded 的 IoError。解码输入 Array 的 size 已受 Int 上限约束；不能因内部 target usize 可表示更长数据而发布违反上限的 String。clone 不扩大已有长度。

### 同步 IO 与资源责任

便利文件、标准流、[文件输出流](#文件输出流-filesink)、元数据与目录创建同步阻塞，不隐式创建线程。`FileSink`（v0.106）与 [`FileSource`](#文件读取流-filesource-与标准输入原始字节)（v0.107）是显式流 owner，其余流 owner 仍由后继合同定义。路径使用 UTF-8 String，拒绝内嵌 NUL，不展开 `~`、环境变量或通配符。相对路径以进程工作目录解释，不规范化大小写，不承诺沙箱隔离或消除检查与使用之间的竞争。

| 公开接口 | 合同 |
|---|---|
| `File.readBytes(path: String, maxBytes: Int): Result<Array<UByte>, IoError>` | 非负显式上限；循环短读到 EOF，超过上限报 LimitExceeded，不返回截断成功 |
| `File.readText(path: String, maxBytes: Int): Result<String, IoError>` | 复用 readBytes 和严格 UTF-8；非法输入为 InvalidEncoding，不静默替换 |
| `File.writeBytes(path: String, bytes: Array<UByte>): Result<Unit, IoError>` | 创建或截断普通文件，循环短写；失败可能留下前缀，不承诺原子替换／持久化 |
| `File.writeText(path: String, text: String): Result<Unit, IoError>` | 精确 UTF-8 写出，不自动加换行；资源行为同 writeBytes |
| `File.writeBytesAt(path: String, offset: Long, bytes: Array<UByte>): Result<Unit, IoError>` | 在已有普通文件内[定位写入](#定位写与同步)，文件长度不变 |
| `File.sync(path: String): Result<Unit, IoError>` | 对已有普通文件执行 [fsync](#定位写与同步) |
| `Directory.sync(path: String): Result<Unit, IoError>` | 对已有目录执行 [fsync](#定位写与同步) |
| `File.sink(path: String, append: Boolean): Result<FileSink, IoError>`（v0.106） | 返回前真实打开；`append = false` 创建或截断，`true` 创建或追加，`FileSink` 的 `write`、`writeBytes`、`flush` 与 `own close` 见[文件输出流](#文件输出流-filesink) |
| `Directory.list(path: String, maxEntries: Int): Result<Array<DirectoryEntry>, IoError>` | 非递归；排除 . 与 ..；超过显式非负上限报错；结果本身无顺序保证 |
| `Path.join(parent: String, child: String): Result<String, IoError>` | 词法拼接，遵循下文 [Path.join](#pathjoin-词法拼接) 合同 |
| `stdout.write(text: String)`／`stderr.write(text: String)` | 返回 Result<Unit, IoError>；write-all，不自动加换行；不改变现有 println 行为 |
| `stdout.writeBytes(bytes: Array<UByte>)`／`stderr.writeBytes(bytes: Array<UByte>)`（v0.102） | 返回 `Result<Unit, IoError>`，仅在调用期间共享借用整个数组，按顺序[写尽全部字节](#无库缓冲的-stdout)，成功或失败后数组仍可用 |
| `stdout.flush()`／`stderr.flush()` | 返回 Result<Unit, IoError>；把本库缓冲交给宿主，不等于磁盘 fsync |
| `stdin.readLine(maxBytes: Int): Result<String?, IoError>` | EOF 前无字节为 null，空行为空 String；LF／CRLF 去终止符；EOF 的剩余字节仍返回一行 |
| `File.source(path: String): Result<FileSource, IoError>`（v0.107） | 返回前只读打开并拒绝目录；`read` 与 `own close` 见[文件读取流](#文件读取流-filesource-与标准输入原始字节) |
| `stdin.readBytes(maxBytes: Int): Result<Array<UByte>?, IoError>`（v0.107） | 一次读取原始字节，EOF 为 null，可与 readLine 按调用顺序混用 |
| `stdin.awaitBytes(maxBytes: Int): Result<Array<UByte>?, IoError>`（v0.109） | 同 readBytes，但非阻塞标准输入暂时无数据时[等到可读](#文件读取流-filesource-与标准输入原始字节)再读 |
| `stdin`／`stdout`／`stderr` 的 `info()`、`isTerminal()`（v0.107） | 只读的[标准流信息](#标准流信息与环境变量)，不公开描述符 |
| `File.metadata(path: String)`／`File.linkMetadata(path: String)`：`Result<FileMetadata, IoError>`（v0.108） | stat／lstat 快照：种类、普通文件大小与修改时间纳秒，见[文件元数据与目录创建](#文件元数据与目录创建) |
| `Directory.create(path: String)`／`Directory.createAll(path: String)`：`Result<Unit, IoError>`（v0.108） | 单级／逐级创建目录；`File.isSameFile` 与读写流的 `metadata()` 同节 |
| `File.remove(path: String)`／`File.rename(from: String, to: String, replace: Boolean)`：`Result<Unit, IoError>`（v0.110） | 删除一个非目录条目；宿主原子改名，`replace = false` 时目标已存在即失败，见[文件元数据与目录创建](#文件元数据与目录创建) |
| `File.create(path: String): Result<FileSink, IoError>`（v0.110） | 排他创建并返回 `FileSink`，已存在（含悬空链接）即失败，同节 |
| `File.readLink`／`File.createSymbolicLink`／`File.fileId`／`File.linkFileId`／`File.mapping`（v0.110） | 读写符号链接、文件身份与只读切片读取，同节；`Path.isAbsolute`／`parent`／`fileName`／`extension` 见 [Path.join 词法拼接](#pathjoin-词法拼接) |

`koven.io.IoErrorKind` 公开七个稳定 case：InvalidInput、NotFound、PermissionDenied、InvalidEncoding、LimitExceeded、Interrupted 与 Other。普通 MoveOnly class `IoError(kind: IoErrorKind, operation: String, path: String?, description: String, reason: IoErrorReason)`（v0.109 起五个字段）提供同名公开只读字段与普通构造器，并实现预声明接口 `Display`（`toString()` 返回 `"<operation>: <description>"`，不含原因，可直接作为 `main(): Result<Unit, IoError>` 的错误类型）。它独立持有操作、路径和描述。描述供人阅读，跨平台错误合同以稳定分类、原因、操作和适用路径为准。`koven.io.IoErrorReason`（v0.109）补充分类，不替代分类：Unspecified、NotFound（ENOENT）、NotADirectory（ENOTDIR）、LinkLoop（ELOOP，含循环链接）、NameTooLong（ENAMETOOLONG）、WouldBlock（非阻塞描述符暂时不能读写，EAGAIN／EWOULDBLOCK）、BadHandle（EBADF：描述符已关闭，或方向不符，如读管道写端），以及 v0.110 起的 NotSeekable（ESPIPE：管道等不可定位的对象）、AlreadyExists（EEXIST，含目录创建遇到已存在的对象）、IsDirectory（EISDIR，含读流、映射或删除遇到目录）、NoSpace（ENOSPC）、ReadOnlyFilesystem（EROFS）、CrossDevice（EXDEV）、DirectoryNotEmpty（ENOTEMPTY）与 BrokenPipe（EPIPE）。原因只由宿主失败给出，同一次失败的分类仍按下文各宿主原因表：NotFound 与 NotADirectory 的分类都是 NotFound，其余非 Unspecified 原因的分类都是 Other。库自身的检查（含 NUL、负上限、超过 maxBytes、InvalidEncoding 等）与表外宿主原因（如 EIO、EACCES、EINVAL）的原因为 Unspecified。原因对运行期链接目标内部的失败同样成立（例如经指向普通文件的链接再取子路径为 NotADirectory），程序不应按路径名称猜测。原因不公开 errno 数值，也不承诺与 libc 一一对应；后续版本可能增加 case，穷尽 `when` 应保留 else 分支或为新增 case 预留处理。用户构造的 IoError 不受上述约束。
#### Path.join 词法拼接

`koven.io.Path` 是公开具名单例 object。join 在调用期以 Borrow 读取两项 UTF-8 String，成功结果是新独立 String，整个操作只处理词法字节。它只将 ASCII `/` 识别为分隔符。安全目录遍历策略由调用者负责。parent 为空或已有尾 `/` 时直接连接，否则插入一个 `/`。反斜杠、已有重复分隔符、parent 点段与其余字节原样保留。同样只做词法处理、不访问宿主、不规范化点段的还有（v0.110）：`isAbsolute(path): Boolean` 以 `/` 开头即为真；`fileName(path): String?` 去掉末尾的 `/` 后取最后一段，空路径或全为 `/` 时为 null；`parent(path): String?` 去掉末尾的 `/` 后取最后一个 `/` 之前的部分并去掉其末尾的 `/`，结果为空时为 `"/"`，空路径、全为 `/` 或没有 `/` 的单段为 null；`extension(path): String?` 取 fileName 中最后一个 `.` 之后的部分，没有 `.`、只有开头的 `.`（如 `.gitignore`）或以 `.` 结尾时为 null。

检查按以下顺序。任一失败返回 `operation` 为 `Path.join` 的 IoError，`path` 独立持有对应的原输入。

1. parent 含 NUL 时返回 InvalidInput，保存原 parent。
2. child 为空、含 NUL 或 `/`，或恰为 `.`、`..` 时返回 InvalidInput，保存原 child。
3. 拼接含插入分隔符的 UTF-8 字节数超过 Int.MAX_VALUE 时返回 LimitExceeded，保存原 parent。等于上限仍合法。

#### 无库缓冲的 stdout

`koven.io.stdout` 是显式导入的标准单例。`write(text: String): Result<Unit, IoError>` 以 Borrow 读取 text，写出全部 UTF-8 字节，包括 U+0000。`writeBytes(bytes: Array<UByte>): Result<Unit, IoError>` 原样写出数组内容，包括零字节和非法 UTF-8 序列，不做文本转换。两者按调用顺序同步写入继承的进程标准输出，不加换行。空输入直接成功。非空输入全部写完才成功，短写后从未写后缀继续，EINTR 重试。失败时已写入前缀可以保留。不重新打开、不截断、不关闭宿主句柄，不保证原子写入或持久化。`flush(): Result<Unit, IoError>` 在无库缓冲的首版直接成功。`println` 保留原有公开行为。写入失败只返回 Err，不另写诊断。两种写入的错误均为 `path = null`，`operation` 分别为 `"stdout.write"` 与 `"stdout.writeBytes"`。失败分类如下。

| 宿主原因 | 分类 |
|---|---|
| 权限拒绝（EACCES、EPERM） | PermissionDenied |
| 文件大小或配额超限（EFBIG、EDQUOT） | LimitExceeded |
| 破管、无效句柄、暂不可写、设备空间不足及其他失败 | Other |

破管（EPIPE）由本次调用返回 Err。非阻塞宿主句柄暂不可写（EAGAIN 或等价错误）时返回 Err。
标准输出由宿主所有，便利操作不关闭该句柄。

#### 无库缓冲的 stderr

`koven.io.stderr` 是显式导入的标准单例，目标为进程标准错误。`write(text: String)`、
`writeBytes(bytes: Array<UByte>)` 和 `flush()` 均返回 `Result<Unit, IoError>`，沿用[标准输出](#无库缓冲的-stdout)
的借用、写尽、重试、空写、flush、宿主句柄与错误分类合同。写入错误的 `path = null`，`operation` 分别为
`"stderr.write"` 与 `"stderr.writeBytes"`。stderr 与 stdout 之间无库缓冲，各次成功写入按调用顺序交给宿主。
两条流在同一终端或管道中的交错由宿主决定。abort 报告与 `main` 的 Err 报告保持原有行为。

#### 便利文件读写

`koven.io.File` 是显式导入的标准单例。以下四个函数以 Borrow 读取实参，错误的 `operation` 为函数全名（`File.readBytes`、`File.readText`、`File.writeBytes`、`File.writeText`），`path` 独立持有原路径。
按下列顺序检查，首个失败即返回 Err。

1. 路径含 NUL 或读取的 maxBytes 为负时返回 InvalidInput，不访问宿主。
2. 宿主打开、读、写或关闭失败时按下表分类。
3. 读取超过 maxBytes 返回 LimitExceeded，不返回截断结果，等于上限仍合法。随后 readText 对非严格 UTF-8 返回 InvalidEncoding。

| 宿主原因 | 分类 |
|---|---|
| 不存在或父路径不是目录（ENOENT、ENOTDIR） | NotFound |
| 权限拒绝（EACCES、EPERM） | PermissionDenied |
| 文件大小或配额超限（EFBIG、EDQUOT） | LimitExceeded |
| 目录、设备空间不足、IO 错误及其他失败（如 EISDIR、ENOSPC、EIO） | Other |

各宿主原因表适用处同时按[错误原因](#同步-io-与资源责任)给出 `IoError.reason`：ENOENT 为 NotFound，ENOTDIR 为 NotADirectory，ELOOP、ENAMETOOLONG、EAGAIN／EWOULDBLOCK、EBADF 依次为 LinkLoop、NameTooLong、WouldBlock、BadHandle（后四者分类仍为 Other），其余为 Unspecified。标准输出与标准错误的写入同样给出 WouldBlock、BadHandle；三个标准流的 `info()` 按本表给出原因（宿主 fstat 实际只会遇到 BadHandle 一类，如该流已关闭）。EINTR 自动重试，File 不产生 Interrupted。`writeBytes` 和 `writeText` 以 `O_WRONLY | O_CREAT | O_TRUNC` 打开，新文件权限为 0666 并受进程 umask 约束。关闭遵循[便利文件 API 的关闭规则](#标准流与便利文件)。

#### 定位写与同步

三项操作仅在调用期间共享借用路径和传入的字节数组，不创建、不截断。调用者须保证单写者，相关操作期间路径指向和文件大小稳定。
错误的 `operation` 分别为 `File.writeBytesAt`、`File.sync`、`Directory.sync`，`path` 独立持有原路径。失败时文件可能已被修改，不承诺原子性、回滚或断电后的数据保全。

1. 路径含 NUL、定位写的 `offset` 为负或 `offset + bytes.size` 超出 `Long` 范围时，访问宿主前返回 `InvalidInput`。
2. 三者均拒绝路径末段的符号链接。两个 File 操作要求已有普通文件，`Directory.sync` 要求已有目录。检查发现类型不符时返回 `Other`，打开等宿主调用失败按[上表](#便利文件读写)分类。
3. `writeBytesAt` 从文件开头按字节定位，写入区间右端点超过当前文件长度时在写入前返回 `InvalidInput`。空数组也检查目标与位置，允许偏移恰好等于文件长度。
   按顺序写尽全部字节，短写后从未写后缀继续，尚有剩余却无进展时返回 `Other`。区间外字节不变，不隐式同步。
4. 两个 `sync` 操作分别对打开的文件或目录执行宿主 `fsync`。文件同步不替代父目录同步。宿主不支持同步时按实际错误返回。
5. 除 `close` 外，宿主调用因 EINTR 中断时重试。自行打开的句柄只关闭一次，即使 `close` 返回 EINTR 也不重试。按[关闭规则](#标准流与便利文件)保留首个错误。

#### 基础数学 `koven.math`

`koven.math` 由显式导入的标准源提供，命名对齐 Kotlin `kotlin.math`。本节覆盖下面三表；v0.92 起 `pow` 以
[可信扩展声明](05-declarations-callables.md#可信扩展声明)提供，v0.96 起启用 `absoluteValue` 与 `sign` 只读扩展属性。
三角、指数与对数函数尚未启用；启用时其结果不保证跨平台逐位一致。

| 声明 | 类型 | 合同 |
|---|---|---|
| `abs(x)` | `Int`、`Long`、`Float`、`Double` 各一重载 | 整数在 `MIN_VALUE` 处按[整数溢出](04-expressions-operators.md#整数溢出与除零)规则 abort；浮点清除符号位，`abs(NaN)` 为 NaN |
| `checkedAbs(x)` | `Int`、`Long` 各一重载，返回 `T?` | 结果可表示时返回该值，`MIN_VALUE` 返回 `null`，不 abort |
| `min(a, b)` / `max(a, b)` | 同类型 `Int`、`Long`、`Float`、`Double` 各一重载 | 浮点任一操作数为 NaN 时结果为 NaN；`-0.0` 小于 `0.0` |
| `clamp(value, minValue, maxValue)` | 同类型 `Int`、`Long`、`Float`、`Double` 各一重载 | `minValue > maxValue` 时显式 abort；浮点 `value` 为 `NaN` 时返回 `NaN`，任一界为 `NaN` 时对应 `<` / `>` 比较为 `false`（不以 `NaN` 替换 `value`） |
| `sqrt(x)` | `Float`、`Double` | IEEE 754 正确舍入；负数（不含 `-0.0`）返回 NaN |
| `floor(x)` / `ceil(x)` | `Float`、`Double` | 向负/正无穷取整，结果仍为浮点；NaN、无穷与 `±0.0` 原样返回 |
| `round(x)` | `Float`、`Double` | 取最近整数，恰在两整数中间时取偶数（同 Kotlin `round`）；结果仍为浮点 |

`Float` 重载按 `Float` 位宽计算与舍入，不经 `Double` 中转改变结果。

`pow` 扩展（v0.92，同样须 import `koven.math`）：

| 声明 | 合同 |
|---|---|
| `borrow fun Double.pow(x: Double): Double`、`borrow fun Float.pow(x: Float): Float` | `this` 的 `x` 次幂 |
| `borrow fun Double.pow(n: Int): Double`、`borrow fun Float.pow(n: Int): Float` | `this` 的 `n` 次幂；`n` 按其精确整数值参与，奇偶性与特殊值判定不因数值转换改变 |

- 特殊值按 C11 附录 F 的 `pow`（IEEE 754-2008）：`y` 为 `±0` 时结果为 `1`（含 `this` 为 NaN）；`this` 为 `1` 时结果为 `1`
  （含 `y` 为 NaN）；其余含 NaN 的情形为 NaN；有限负底数与有限非整数指数为 NaN；`(-1).pow(±∞)` 为 `1`；`±0`、`±∞` 底数
  与 `±∞` 指数按该附录给出 `±0` 或 `±∞`，负底数的符号由整数指数的奇偶性决定。溢出得 `±∞`，下溢得 `±0` 或次正规数。
  不 abort。`1.0.pow(NaN)` 与 `(-1.0).pow(±∞)` 为 `1`，与 Kotlin/JVM（`Math.pow` 为 NaN）不同。
- 普通值的结果不保证正确舍入，也不保证跨平台逐位一致。
- `Float.pow(x: Float)` 按 `Float` 位宽计算（`powf`）；`Float.pow(n: Int)` 是上文“`Float` 重载不经 `Double` 中转”的例外：
  先把 `this` 与 `n` 精确转为 `Double` 计算，再按就近舍入收窄为 `Float`，以保持 `n` 的奇偶性（同 Kotlin/JVM）。

除上述声明外，`koven.math` 不向未导入的文件注入名称；同名的用户顶层函数按普通 overload set 规则共存或冲突。
`Double`/`Float` 没有同名成员 `pow`，按[查找规则](05-declarations-callables.md#可信扩展声明)直接选择扩展；
`2.0.pow(3)` 选 `Int` 重载，`2.0.pow(3.0)` 选 `Double` 重载。

`absoluteValue` 与 `sign` 扩展属性（v0.96，须显式 import `koven.math`）：

| 声明 | 合同 |
|---|---|
| `val Int.absoluteValue: Int`、`val Long.absoluteValue: Long`、`val Float.absoluteValue: Float`、`val Double.absoluteValue: Double` | 与 `abs(this)` 同合同：整数在 `MIN_VALUE` 处按整数溢出规则 abort；浮点清除符号位，`NaN` 为 `NaN` |
| `val Int.sign: Int`、`val Long.sign: Int` | 负数为 `-1`，零为 `0`，正数为 `1` |
| `val Float.sign: Float`、`val Double.sign: Double` | 正非零为 `1.0`，负非零为 `-1.0`，`+0.0` 与 `-0.0` 保留符号返回自身，`NaN` 返回 `NaN` |

#### 任意精度数值 `BigInt` 与 `BigDecimal`

`koven.math`（v0.105）另由标准源 `koven/math/big.ko` 以纯 Koven 实现提供任意精度整数 `BigInt`、精确十进制 `BigDecimal`、舍入模式 `RoundingMode` 与错误类型 `MathError`，不经浮点中转。该源按需加载：只有编译单元中某个用户源写了 `import koven.math.*` 或精确导入这四个名称之一时才加入单元，否则这些名称未解析（L0080）；只导入 `koven.math` 原有函数不加载它。`BigInt`、`BigDecimal` 是 move-only `value class`，构造器不向用户公开（L0143），表示私有。默认参数为 Borrow：除 `fromParts` 的系数外，运算只借用 receiver 与操作数，结果是独立 owner，两个输入之后仍可使用；需要第二个 owner 时调用 `clone()`。

| 公开接口 | 合同 |
|---|---|
| `BigInt.fromLong(value: Long)`、`BigDecimal.fromLong(value: Long)` | 精确转换，含 `Long.MIN_VALUE`；`BigDecimal` 的 scale 为 0 |
| `BigInt.parse(text: String): Result<BigInt, MathError>` | 全串匹配 ASCII `[+-]?[0-9]+`，允许前导零，`-0` 得零 |
| `BigDecimal.parse(text: String): Result<BigDecimal, MathError>` | 全串匹配 ASCII `[+-]?[0-9]+([.][0-9]+)?`，scale 为小数位数；`+00012.00` 为 `12.00`，`-0.00` 为 `0.00` |
| `BigDecimal.fromParts(coefficient: BigInt, scale: Int): Result<BigDecimal, MathError>` | 值为 `coefficient × 10^-scale` |
| `clone()`、`signum(): Int`、`compareTo(other): Int`、`negate()`、`abs()`、`BigInt.isZero(): Boolean`、`BigInt.toBigDecimal()` | 不失败；比较按数值，返回 -1、0、1（`1.20` 与 `1.2` 为 0）；`toBigDecimal` 的 scale 为 0 |
| `add(other)`、`subtract(other)`、`multiply(other)` | 返回 `Result<T, MathError>` 的精确结果；`BigDecimal` 加减的 scale 取两者较大值，乘法取两者之和 |
| `BigInt.divRem(other: BigInt): Result<Pair<BigInt, BigInt>, MathError>` | `first` 为向零截断的商，`second` 为余数：`this = first × other + second`、`abs(second) < abs(other)`，非零余数与被除数同号 |
| `toLongExact(): Result<Long, MathError>` | 超出 `Long` 为 OutOfRange；`BigDecimal` 先按 Unnecessary 变为 scale 0，`12.00` 得 `12`，`12.01` 为 Inexact |
| `BigDecimal.scale(): Int`、`BigDecimal.unscaledValue(): BigInt` | 返回 scale 与带符号系数的独立复制 |
| `BigDecimal.rescale(newScale: Int, rounding: RoundingMode): Result<BigDecimal, MathError>` | 增加位数补零，减少位数按 `rounding` 舍入 |
| `BigDecimal.divide(other: BigDecimal, targetScale: Int, rounding: RoundingMode): Result<BigDecimal, MathError>` | 结果 scale 为 `targetScale`；一次精确商余后按 `rounding` 舍入，不先近似中间商 |
| `toString()`、`BigDecimal.toPlainString(): String` | 十进制普通格式、无科学计数法，保留 scale 位小数，零不带负号 |

`RoundingMode` 为 `Down`（向零）、`Up`（远离零）、`Floor`（向负无穷）、`Ceiling`（向正无穷）、`HalfUp`（恰半远离零）、`HalfEven`（恰半取偶数末位）与 `Unnecessary`（舍去部分非零时返回 Inexact）；舍去部分为零时不进位，恰半由两倍余数与除数精确比较判定。`MathError` 是实现 `Display` 的无载荷 enum class：`InvalidFormat`（`"invalid number format"`，含空串、只有符号、小数点缺一侧、空白、分组符、指数、`NaN`、`Infinity`）、`DivideByZero`（`"division by zero"`）、`InvalidScale`（`"invalid scale"`）、`Inexact`（`"rounding necessary"`）、`OutOfRange`（`"value out of range"`）与 `LimitExceeded`（`"number size limit exceeded"`）。

资源上限：每个值的有效十进制位数不超过 100000，scale 在 0 至 100000。`BigDecimal.parse`、`fromParts`、`rescale`、`divide` 的 scale 越界为 InvalidScale；乘法得到的 scale、任一结果的位数，以及 `divide` 放大后超过 200000 位的被除数或除数为 LimitExceeded。检查在分配结果前完成；分配失败仍按现行 Abort 合同终止。`==` 沿用 value class 的结构相等：`BigInt` 即数值相等，`BigDecimal` 同时比较 scale（`1.20 == 1.2` 为 false），按数值判等用 `compareTo`。不提供运算符、科学计数法、有效数字上下文、浮点转换与 128 位原生整数。

#### 时间与时长 `koven.time`

`koven.time`（v0.96）由显式导入的标准源提供（须 exact 或 wildcard import），命名对齐 Kotlin `kotlin.time`：
单调时刻 `TimeMark`、日历时刻 `Instant` 与时长 `Duration`。不提供时区、历法、格式化、`Duration.INFINITE`、
`Duration.Display` 或运算符重载（`+`/`-`/`<` 留待 `operator` 启用时纯增量补齐）。

| 公开接口 | 合同 |
|---|---|
| `value class Duration` | 内部以有符号 `Long` 纳秒表示；按 value class 规则自动满足 `Equatable`、`Hashable`、`Copyable`、`Transferable`；构造器不向用户公开 |
| `val Int/Long/Double.nanoseconds/microseconds/milliseconds/seconds/minutes/hours/days: Duration` | 只读扩展属性；整数溢出按[整数溢出](04-expressions-operators.md#整数溢出与除零)规则 abort；`Double` 按纳秒就近舍入、恰在半数取偶数（ties-to-even），`NaN`、`±∞` 与溢出 `Long` 范围均 abort |
| `Duration.inWholeNanoseconds/inWholeMicroseconds/inWholeMilliseconds/inWholeSeconds/inWholeMinutes/inWholeHours/inWholeDays: Long` | 只读属性/方法，向零截断返回整数单位值 |
| `Duration.plus(other: Duration): Duration`、`Duration.minus(other: Duration): Duration` | 纳秒加减，溢出 `Long` 范围 abort |
| `Duration.compareTo(other: Duration): Int` | 返回 `-1`、`0`、`1` |
| `Duration.isNegative(): Boolean`、`Duration.isZero(): Boolean`、`Duration.isPositive(): Boolean`、`Duration.negate(): Duration`、`Duration.absoluteValue: Duration` | `negate()` 与 `absoluteValue` 在 `Long.MIN_VALUE` 纳秒处溢出 abort |
| `value class TimeMark`、`markNow(): TimeMark`、`TimeMark.elapsedNow(): Duration` | 单调时钟；同一进程内两次 `markNow()` 读数不回退；`elapsedNow()` 返回自标记起的非负时长（差值超 `Long` 纳秒上限时 abort）；构造器不向用户公开 |
| `measureTime(block: () -> Unit): Duration` | `block` 为 Borrow 回调，同步调用一次并返回耗时（可变捕获回调受既有闭包边界约束） |
| `value class Instant`、`systemNow(): Instant`、`Instant.epochSeconds: Long`、`Instant.nanosecondsOfSecond: Int` | 系统墙钟（自 Unix 纪元 1970-01-01T00:00:00Z 起，`0 <= nanosecondsOfSecond < 1_000_000_000`）；墙钟可随系统校时回退；提供 `compareTo(other)`、`plus(duration)`、`minus(duration)` 与 `durationSince(earlier)`（先归一化秒差与纳秒差再做受检乘加，超出 `Long` 纳秒范围 abort；墙钟不得用于单调计时或超时）；构造器不向用户公开 |
| `sleep(duration: Duration): Unit` | 非正时长立即返回；被宿主信号（EINTR）中断时继续睡足剩余单调时长；返回时单调时钟前进不少于 `duration` |

时钟读取与 `sleep` 系统调用只经 runtime 平台适配层（不开放用户 FFI）。

#### 文件输出流 `FileSink`

`koven.io.FileSink`（v0.106）是 move-only `value class`，表示一个已打开的输出文件；构造器与字段不向用户公开，用户不能构造、复制、解构它或取得描述符，它只由 `File.sink` 产生并按词法作用域析构。`File.sink(path, append)` 以 Borrow 读取实参，错误的 `operation` 为 `"File.sink"`，`path` 独立持有原路径，按序检查：（1）路径含 NUL 时返回 InvalidInput，不访问宿主，空路径交给宿主（ENOENT → NotFound）；（2）返回 Ok 前完成一次真实打开，截断模式为 `O_WRONLY | O_CREAT | O_TRUNC`、追加模式为 `O_WRONLY | O_CREAT | O_APPEND`，均带 close-on-exec，新文件权限 0666 并受 umask 约束，截断在打开时生效，追加由宿主原生完成，失败按[宿主原因表](#便利文件读写)分类，EINTR 重试；（3）末段符号链接按宿主规则跟随（同便利写入），FIFO、字符设备等可写目标都接受且不做类型预检，目录由宿主拒绝（Other），没有读者的 FIFO 阻塞到读者出现，每个 sink 只打开一次。每次 `File.sink` 是独立的打开文件描述：截断写者各自从开头写，追加写者每次写到当前末尾，sink 绑定打开时的文件，此后路径改名或重建不影响它。

`write(text)` 写出 text 的全部 UTF-8 字节（含 U+0000，不加换行），`writeBytes(bytes)` 原样写出数组；两者返回 `Result<Unit, IoError>`，只在调用期间共享借用 sink 与实参（因此可经 `Map` 的借用视图写入）。空输入直接成功且不调用宿主；非空输入沿用[标准输出](#无库缓冲的-stdout)的写尽、短写续写、EINTR 重试与零进度返回 Other，失败时已写前缀保留，不回滚、不报告前缀长度；破管（EPIPE）返回 Err 而进程不因 SIGPIPE 终止，超过 `RLIMIT_FSIZE` 返回 LimitExceeded 而不因 SIGXFSZ 终止。写错误按宿主原因表分类，`operation` 为 `"FileSink.write"` 或 `"FileSink.writeBytes"`，`path` 独立持有打开时的原路径。`flush()` 无库缓冲，直接成功，不调用宿主，也不是 fsync。`close()` 以 `own` 接收者消费 sink，Ok 与 Err 都不交回描述符；宿主 close 恰好一次，被中断也不重试（描述符数字可能已复用），失败按宿主原因表分类，`operation` 为 `"FileSink.close"`。未 close 的 sink 在作用域末尽力关闭，丢弃错误，不输出、不 abort；`exitProcess` 不运行析构。关闭后使用与重复关闭为 L0131，活动借用期间关闭为 L0135。`FileSink` 不能跨线程转移，并发写顺序不作承诺。`sync()`（v0.110）对打开时的同一描述符做一次 fsync（EINTR 重试），只共享借用 sink，打开后路径被改名或替换也同步正在写的对象；它不同步父目录，不承诺掉电语义，失败按宿主原因表分类，`operation` 为 `"FileSink.sync"`。同句柄定位写与截断不在本版。

#### 文件读取流 `FileSource` 与标准输入原始字节

`koven.io.FileSource`（v0.107）是 move-only `value class`，表示一个已打开的输入文件；与 `FileSink` 相同，构造器与字段不向用户公开，它只由 `File.source` 产生并按词法作用域析构。`File.source(path)` 以 Borrow 读取实参，错误的 `operation` 为 `"File.source"`，`path` 独立持有原路径，按序检查：（1）路径含 NUL 时返回 InvalidInput，不访问宿主，空路径交给宿主（NotFound）；（2）返回 Ok 前以 `O_RDONLY` 带 close-on-exec 真实打开一次，末段符号链接按宿主规则跟随，没有写者的 FIFO 阻塞到写者出现，EINTR 重试，失败按[宿主原因表](#便利文件读写)分类；（3）随后对同一描述符读取元信息，目录在返回前关闭并报 Other（v0.110 起原因 IsDirectory），普通文件、FIFO、字符设备等其余可读目标都接受。每次 `File.source` 是独立的打开文件描述，从开头读并各自维护读取位置；读流绑定打开时的文件，此后路径改名或重建不影响它。

`read(maxBytes: Int): Result<Array<UByte>?, IoError>` 只在调用期间共享借用读流：maxBytes 为负时返回 InvalidInput、为 0 时返回空数组，均不访问宿主；否则做一次宿主读取（EINTR 重试），把读到的 1 到 maxBytes 个字节原样交付为新数组（含零字节与非法 UTF-8，不做文本转换、不拼装全文），本次没有字节（EOF）时返回 null。少于 maxBytes 的结果（短读）不表示 EOF，对普通文件也可能发生；EOF 之后再读仍询问宿主。读错误按宿主原因表分类，`operation` 为 `"FileSource.read"`，失败后读流仍可读取或关闭。`own close()` 的关闭次数、错误与析构同 `FileSink`，`operation` 为 `"FileSource.close"`；关闭后使用与重复关闭为 L0131，活动借用期间关闭为 L0135。`FileSource` 不能跨线程转移，不提供 seek、预读或库缓冲。`readAt(offset: Long, maxBytes: Int)`（v0.110）与 read 返回同一类型，从 offset 做一次宿主定位读（pread，EINTR 重试），不移动 read 的读取位置：offset 或 maxBytes 为负时返回 InvalidInput、maxBytes 为 0 时返回空数组，均不访问宿主；offset 处或之后没有字节（含越过末尾）返回 null；单次同样至多 1 MiB、短读不表示 EOF，管道等不可定位的对象无论 offset 为何都返回 Other，原因 NotSeekable；offset + maxBytes 超出 Long 时读取长度按可表示的范围截短后仍询问宿主，因此可定位对象在 offset 为 Long 最大值时返回 null；`operation` 为 `"FileSource.readAt"`。

`File.mapping(path): Result<FileMapping, IoError>`（v0.110）只读打开一个普通文件（以非阻塞方式打开，FIFO 不会阻塞，随后对同一描述符复核类型）：目录返回 Other/IsDirectory，其余非普通文件返回 InvalidInput，其他失败按宿主原因表分类。`koven.io.FileMapping` 是 move-only `value class`，由私有释放凭据持有打开的描述符，用户代码不能构造或伪造；`size()` 是打开时同一描述符的大小，之后文件变长或变短都不改变它；`readSlice(offset: Long, count: Int): Result<Array<UByte>, IoError>` 只共享借用接收者，offset 或 count 为负返回 InvalidInput，范围越过打开时的大小返回 InvalidInput，count 为 0 返回空数组，其余以 pread 读满 count 个字节（EINTR 重试，不移动任何读取位置），文件在打开后变短、读不满时返回 Other。它不调用 mmap、不交出地址，因此外部截断不会产生 SIGBUS。`own close()` 的关闭次数、错误与析构同 `FileSource`，`operation` 为 `"FileMapping.close"`；其余错误的 `operation` 为 `"File.mapping"` 或 `"FileMapping.readSlice"`，`path` 为打开时的原路径。

`stdin.readBytes(maxBytes)`（v0.107）对继承的标准输入做同样的一次读取：负上限、零上限与 EOF 的处理同 `FileSource.read`，宿主失败按宿主原因表分类（已关闭的标准输入为 Other），错误为 `operation = "stdin.readBytes"`、`path = null`。它与 readLine 都不做库缓冲，按调用顺序混用时各自只消费所返回的字节；终端上 EOF 之后再读仍询问宿主。 `stdin.awaitBytes(maxBytes)`（v0.109）的负上限、零上限、EOF、短读与错误分类同 `stdin.readBytes`，错误的 `operation` 为 `"stdin.awaitBytes"`、`path = null`。区别只在宿主报告暂时无数据（原因 WouldBlock）时：它对继承的标准输入等待可读（宿主 poll，无超时，EINTR 重试），直到有数据、写端全部关闭或出现错误，然后再做一次读取并按其结果返回；等待本身失败按宿主原因表分类。它不改变描述符的阻塞标志（该标志可能与其他进程共享），不预读、不做库缓冲，永久错误（如 BadHandle）照常返回而不等待、不重试，等待期间不占用处理器。阻塞的标准输入上它与 readBytes 行为相同。`stdin.readBytes` 与 readLine 不等待：非阻塞标准输入暂时无数据时返回 Other，原因 WouldBlock。FileSource 由 `File.source` 阻塞打开，本版不提供它的等待读取；awaitBytes 不提供超时或取消。

#### 标准流信息与环境变量

`stdin`、`stdout`、`stderr` 各提供（v0.107）`info(): Result<StreamInfo, IoError>` 与 `isTerminal(): Boolean`，只读查询继承的描述符，不公开描述符数字，不关闭或改变标准流。`info` 对描述符读取一次元信息，失败（如该流已关闭）返回 Other，`operation` 为 `"stdin.info"`、`"stdout.info"` 或 `"stderr.info"`，`path = null`。`koven.io.StreamKind` 公开 File、Directory、Pipe、Terminal、CharacterDevice、Socket、Other 七个 case，Terminal 是宿主 isatty 认可的字符设备。普通 MoveOnly class `StreamInfo(kind: StreamKind, size: Long?, position: Long?, blockSize: Long?)` 提供同名公开只读字段与普通构造器：`size` 只对 File 为宿主文件大小（总大小，不扣除继承的读取位置），`position` 只对 File 为查询时的当前偏移（宿主拒绝定位时为 null），`blockSize` 为宿主报告的正块大小，没有时为 null，不伪造固定值；其余字段为 null，用户构造的值不受这些约束。字段是查询时的快照。`isTerminal()` 只看宿主 isatty，不读环境变量，任何失败都为 false。三条流各提供（v0.111）`terminalSize(): Result<TerminalSize?, IoError>`，对该流描述符查询一次宿主窗口尺寸（TIOCGWINSZ，EINTR 重试），返回 value class `TerminalSize(rows: Int, columns: Int)`：不是终端，或行列任一为 0 时返回 null；其余失败（如该流已关闭，原因 BadHandle）返回 Other，`operation` 为 `"stdin.terminalSize"`、`"stdout.terminalSize"` 或 `"stderr.terminalSize"`，`path = null`；尺寸是查询时的快照，不提供尺寸变化通知。`stdin.withRawMode<T>(block: () -> T): Result<T, IoError>`（v0.111）在调用期间把标准输入所在终端切换为原始模式并运行 block：先保存当前设置，按宿主 cfmakeraw 关闭回显、规范行缓冲、信号键（Ctrl-C 等不再产生信号）、流控与输入输出换行转换（此时输出的 LF 不再补 CR），再立即生效；block 返回后立即写回保存的设置并返回 `Ok(block 的结果)`。标准输入不是终端时返回 InvalidInput、不改变任何设置也不运行 block；保存或切换失败返回 Other 并按宿主原因表给出原因，block 不运行；写回失败返回 Other，block 的结果随之丢弃。原始模式是终端的进程级状态：嵌套调用与其他线程同时进入的作用域共用同一次切换，第一个进入的作用域保存设置并切换，最后一个结束的作用域写回，写回失败时保存的设置留待进程结束前再写回一次。任一线程在作用域期间调用 `exitProcess` 或发生 abort 时，进程结束前先写回保存的设置，此后其他线程的进入返回 Other、不再切换终端，写回不再重复，所以结束前终端的最后一次变更是这次写回（abort 报告在写回之后输出，多个线程的 abort 照常排队）；被外部信号终止时不恢复。`operation` 为 `"stdin.withRawMode"`，`path = null`；不提供带超时的读取、逐项设置终端标志或修改 stdout／stderr 所在终端的接口。

`koven.system.getenv(name: String): Result<String?, IoError>`（v0.107）以 Borrow 读取 name，只读取进程当前环境：变量不存在返回 null，空值返回空 String，值不是严格 UTF-8 时返回 InvalidEncoding，不替换字节；name 为空、含 `=` 或 NUL 时返回 InvalidInput，不访问宿主。错误的 `operation` 为 `"getenv"`，`path = null`。Koven 不提供修改环境的接口。
#### 进程调用名与工作目录
`koven.system.invocationName(): Result<String?, IoError>`（v0.109）返回进程启动时 native 入口收到的原始 argv[0]：调用者交给 exec 的写法原样保留（裸名、相对或绝对路径、符号链接别名或任意自定义名称），不取 basename、不按 PATH 查找、不解析链接，既不是可执行文件的真实路径，也不是工作目录。`main(args)` 的 args 仍不含它。argc 为 0、argv[0] 为空指针，或进程不是由 Koven native 入口启动（如 C 库导出被宿主程序调用）时返回 null；argv[0] 为空串时返回空 String。argv[0] 不是严格 UTF-8 时返回 InvalidEncoding，不替换字节，也不影响进入 entry；超出 String 长度上限时返回 LimitExceeded。每次调用返回新的独立 owner。`kovenc run` 下它是 kovenc 生成的临时可执行文件路径，形态不作承诺。`koven.system.currentDirectory(): Result<String, IoError>`（v0.109）返回宿主 getcwd 报告的当前工作目录绝对路径（符号链接通常已解析），不读取 `PWD` 环境变量，不做规范化，不预设路径长度上限。工作目录已被删除等宿主失败按[宿主原因表](#便利文件读写)分类（ENOENT 为 NotFound）；不是严格 UTF-8 时返回 InvalidEncoding；超出 String 长度上限时返回 LimitExceeded。Koven 不提供修改工作目录、查询可执行文件路径或其他进程信息的接口。两者错误的 `operation` 分别为 `"invocationName"` 与 `"currentDirectory"`，`path = null`。它们与 `getenv` 在同一份标准源：只在用户源引用其中任一名称（精确导入、别名导入或限定名）或通配导入 `koven.system` 时加载，并带上 `koven.io`。
#### 子进程 `Process`
`koven.system.Process`（v0.111）同步运行一个子进程并等待它结束：`status(program, args): Result<ExitStatus, IoError>` 让子进程继承标准输入、输出与错误；`output(program, args, maxBytes): Result<ProcessOutput, IoError>` 继承标准输入，经两条管道同时读取子进程的标准输出与错误（不做文本转换）；`statusWith(program, args, cwd, env)` 与 `outputWith(program, args, cwd, env, maxBytes)` 另接受 `cwd: String?`（null 为继承当前工作目录）与 `env: Array<String>?`（null 为继承当前环境，否则以这些 `KEY=VALUE` 项整体替代子进程环境）。子进程的 argv 为 program 原文加 args，不经 shell；program 含 `/` 时按路径执行，否则按当前进程的 `PATH` 查找（宿主 posix_spawnp 语义，不看 env 参数里的 PATH）。全部实参以 Borrow 读取。program 为空，program、args、cwd 或 env 项含 NUL，env 项缺少 `=` 或以 `=` 开头，或 maxBytes 为负时返回 InvalidInput，不访问宿主。启动失败按宿主原因分类：找不到为 NotFound（原因 NotFound；指定 cwd 时 description 为 `"program or working directory not found"`，因为宿主不区分二者），权限为 PermissionDenied，路径中某段不是目录为 NotFound（原因 NotADirectory），链接过多与名字过长为 Other（原因 LinkLoop、NameTooLong），其余为 Other。子进程非零退出或被信号终止不是错误：普通 class `ExitStatus(code: Int?, signal: Int?)` 正常退出时 code 为 0 到 255、signal 为 null，被信号终止时 code 为 null、signal 为信号编号，`isSuccess()` 仅在 code 为 0 时为 true；普通 class `ProcessOutput(status: ExitStatus, stdout: Array<UByte>, stderr: Array<UByte>)` 持有状态与两份原始字节。output 两条流合计超过 maxBytes 时向子进程发送 SIGKILL、回收后返回 LimitExceeded，不返回部分输出。每次调用在所有返回路径上关闭自己建立的管道并回收子进程（等待 EINTR 重试，不留僵尸进程）；这些管道带 close-on-exec，其他线程同时启动的子进程不会继承，Koven 自己打开的文件与套接字同样不被子进程继承。不提供向子进程写入标准输入、流式读取、超时、后台运行、终止或进程组接口；等待期间不屏蔽或改变父进程的信号处置。错误的 `operation` 为 `"Process.status"`、`"Process.output"`、`"Process.statusWith"` 或 `"Process.outputWith"`，`path = null`。`Process`、`ExitStatus` 与 `ProcessOutput` 与 `getenv` 同源，按同一规则按需加载。
#### 文件元数据与目录创建

`koven.io.FileMetadata(kind: DirectoryEntryKind, size: Long?, modifiedTimeNanos: Long?)`（v0.108）是普通 MoveOnly class，提供同名公开只读字段与普通构造器，不含权限与所有者，用户构造的值不受下述约束。`File.metadata(path)` 对路径做一次 stat，跟随末段链接（与便利文件读写一致）；`File.linkMetadata(path)` 不跟随末段链接，末段是链接时 kind 为 Symlink。`size` 只对 File 为宿主文件大小，其余种类为 null；`modifiedTimeNanos` 为自 Unix 纪元起的纳秒数，允许负值（1970 年以前），宿主不提供或 `秒 × 10⁹ + 纳秒` 的结果超出 Long 范围时为 null，不回绕；精度由文件系统决定，不承诺单调。路径含 NUL 时返回 InvalidInput 且不访问宿主，空路径交给宿主（NotFound），宿主失败按[宿主原因表](#便利文件读写)分类，EINTR 重试；`operation` 为 `"File.metadata"` 或 `"File.linkMetadata"`，`path` 独立持有原路径。`File.isSameFile(a, b): Result<Boolean, IoError>` 先检查 a、再检查 b 是否含 NUL，然后先 stat a、再 stat b（均跟随链接），比较设备与 inode 而不公开二者；失败返回所涉路径的错误（a 失败时不查询 b），`operation` 为 `"File.isSameFile"`。结果只表示两次查询各自看到的对象，不消除检查与使用之间的竞争。 `FileSource.metadata()` 与 `FileSink.metadata()`（v0.108）对打开时得到的同一描述符做一次 fstat，只在调用期间共享借用接收者，不移动读写位置，不按路径重新查找（打开后路径改名、重建或删除都不影响结果）；大小表示宿主已看到的文件状态，不承诺包含尚未 flush 的缓冲写入。失败按宿主原因表分类，`operation` 为 `"FileSource.metadata"` 或 `"FileSink.metadata"`，`path` 为打开时的原路径，失败后流仍可使用或关闭。

`Directory.create(path)` 与 `Directory.createAll(path)`（v0.108）返回 `Result<Unit, IoError>`，以 Borrow 读取实参；新目录按宿主默认 0777 受 umask 约束，不提供权限或所有者参数。路径含 NUL 时返回 InvalidInput 且不访问宿主；空路径交给宿主（NotFound），逐级创建不因没有任何一级而成功。`create` 只建最后一级，父目录必须存在；已存在的对象（不论类型，含根目录）返回 Other，description 为 `"already exists"`（v0.110 起原因 AlreadyExists）。`createAll` 去掉重复与末尾分隔，只剩分隔的绝对路径视为根目录，从首段起逐级创建：某级已存在时跟随链接复核，是目录（含指向目录的链接）则继续，否则返回 Other，description 为 `"already exists and is not a directory"`（原因同为 AlreadyExists）；复核失败（对象在两步之间消失）按宿主原因表分类且不重试，其余失败同样按宿主原因表分类。失败时已建成的上级目录保留，不回滚，也不报告建到哪一级；复核不消除路径竞态。「已存在」不新增 IoErrorKind case，v0.110 起两者的原因为 AlreadyExists，程序据原因而不是 description 判断。`operation` 为 `"Directory.create"` 或 `"Directory.createAll"`。

`File.remove(path)`、`File.rename(from, to, replace)` 与 `File.create(path)`（v0.110）以 Borrow 读取实参，路径含 NUL 时返回 InvalidInput 且不访问宿主，其余失败按宿主原因表分类。`remove` 宿主 unlink 一次（EINTR 重试）：末段是链接时删链接本身，硬链接只删这个名字，目录一律拒绝（Other，原因 IsDirectory；macOS 的 unlink 对目录报 EPERM，此时以不跟随链接的 lstat 复核后同样报 IsDirectory，复核只影响失败分类，不在删除前检查），已打开的读写流不受影响。`rename` 直接采用宿主的原子改名（EINTR 重试），不预先检查类型，目录与链接本身照宿主语义移动：`replace = true` 原子替换已存在的目标，`false` 时目标已存在（含悬空链接）返回 Other/AlreadyExists 且不动目标（Linux 经 `syscall` 调 renameat2 RENAME_NOREPLACE，macOS renamex_np RENAME_EXCL）；宿主或文件系统不支持不替换改名时明确返回 Other（description 说明不受支持或被拒绝，原因 Unspecified），不退化为非原子实现，也不提高 Koven 的运行门槛；跨文件系统为 Other/CrossDevice，目标是非空目录为 Other/DirectoryNotEmpty；错误的 `path` 为 to（from 含 NUL 时为 from）。`create` 以 `O_WRONLY | O_CREAT | O_EXCL` 带 close-on-exec 打开，新文件 0666 受 umask 约束，已存在（含悬空链接，不跟随）返回 Other/AlreadyExists 且不留下文件，成功后的 `FileSink` 与 `File.sink` 相同。三者的 `operation` 分别为 `"File.remove"`、`"File.rename"`、`"File.create"`，不提供目录删除、递归、复制或跨文件系统移动。

`File.readLink(path): Result<String, IoError>`（v0.110）读出末段符号链接保存的原始目标（不规范化、不跟随后续链接），目标不是合法 UTF-8 时返回 InvalidEncoding，末段不是链接时按宿主原因表返回 Other；`File.createSymbolicLink(target, linkPath): Result<Unit, IoError>` 创建指向 target 的链接（不检查 target 是否存在），linkPath 已存在返回 Other/AlreadyExists；两者路径含 NUL 时返回 InvalidInput 且不访问宿主，`path` 分别为 path 与 linkPath（target 含 NUL 时为 target）。`koven.io.FileId(device: Long, inode: Long)`（v0.110）是公开构造的 value class，表示宿主设备号与 inode；`File.fileId(path)` 跟随末段链接，`File.linkFileId(path)` 不跟随，`FileSource.fileId()` 与 `FileSink.fileId()` 对打开时的同一描述符做 fstat；失败同 metadata，`operation` 为对应方法名。FileId 只在同一主机、对象仍存在期间可比较，不承诺跨重启或跨网络文件系统稳定。

#### 标准流与便利文件

readLine 上限按终止符之前的原始字节计；超额／编码错误后 stdin 状态未恢复，不保证下一次调用续行。readLine 的错误使用 `operation = "stdin.readLine"` 与 `path = null`，检查按以下顺序：maxBytes 为负时返回 InvalidInput，不读取 stdin；宿主读取失败按[便利文件读写](#便利文件读写)的宿主原因表分类；终止符之前的字节超过 maxBytes 时返回 LimitExceeded，不返回截断行，等于上限仍合法；行内容不是严格 UTF-8 时返回 InvalidEncoding。EOF 前的孤立 CR 不是终止符，计入内容。readLine 不做库缓冲，只消费到所返回行的终止符为止。宿主 EINTR 在无进展时重试，已读写部分保留进度；无法重试的中断才返回 Interrupted。

便利文件 API 在所有正常返回路径关闭自己打开的句柄。操作与关闭都失败时保留操作错误，只有关闭失败时返回关闭错误。关闭失败不得无条件重试，以免误关已复用句柄。标准流不归调用者所有，不关闭宿主标准句柄。显式可关闭流 owner 须定义 close 次数、drop 的尽力清理及不可观测错误，不能由 RAII 推导关闭必成功；[`FileSink`](#文件输出流-filesink) 与 [`FileSource`](#文件读取流-filesource-与标准输入原始字节) 按此定义。

`koven.io.DirectoryEntryKind` 公开 File、Directory、Symlink、Other 四个 case。普通 MoveOnly class `DirectoryEntry(name: String, kind: DirectoryEntryKind, size: Long?)` 持有 name，提供同名公开只读字段与普通构造器。仅 `Directory.list` 保证只有普通文件带 size，用户构造的值不受此约束。宿主大小无法表示、条目消失、不可读或文件名无法表示时整个调用失败，释放已建条目，不返回部分列表。列表不保证原子快照。条目元信息读取不跟随链接。入口目录与四个便利读写函数按宿主规则打开路径，[定位写与同步](#定位写与同步)另行限制末段链接。

`koven.io.Directory` 是显式导入的标准单例，`list` 以 Borrow 读取实参。错误的 `operation` 为 `Directory.list`，`path` 独立持有原 path（条目级错误亦然）。检查按以下顺序，任一失败即返回 Err：

1. 路径含 NUL 时返回 InvalidInput，不访问宿主。
2. maxEntries 为负时返回 InvalidInput，不访问宿主。
3. 打开、枚举或读取元信息失败按[宿主原因表](#便利文件读写)分类（入口 ENOTDIR 或条目消失为 NotFound），EINTR 自动重试，不产生 Interrupted。
   普通文件大小为负返回 Other。条目数（不计 `.`、`..`）超过 maxEntries 返回 LimitExceeded，等于上限仍合法。
4. 任一条目名不是严格 UTF-8 时返回 InvalidEncoding。

结果无顺序保证，因此多个条目同时满足第 3、4 步的失败条件时，报告哪一个跨运行不确定。关闭目录句柄遵循便利文件 API 的关闭规则。

#### 网络 owner 与 `koven.net`

`koven.net` 由显式导入的标准源提供（exact 或 wildcard import），不进入全局查找。本版启用下列表面；
组播与广播、取消随后续版本另行启用。网络调用（含主机名解析）同步阻塞；除带时限解析在后台线程查询（见下文超时）外不隐式创建线程。

| 公开接口 | 合同 |
|---|---|
| `enum class IpAddr { V4(a: UByte, b: UByte, c: UByte, d: UByte), V6(s0: UShort, …, s7: UShort), V6Scoped(s0: UShort, …, s7: UShort, scope: UInt) }` | 数字地址；`V6Scoped` 为带区域编号的 IPv6 地址，见下文 scope 规则；按 enum 规则自动满足 `Equatable`；实现 `Display`：IPv4 点分十进制，IPv6 按 RFC 5952 小写压缩，`V6Scoped` 在其后写 `%` 与十进制 scope（如 `fe80::1%2`）；以后可能追加 case，对 `IpAddr` 的穷尽 `when` 应保留 `else` |
| `value class SocketAddr(val ip: IpAddr, val port: UShort)` | 端口以 `UShort` 表示 0–65535；自动满足 `Equatable`；`Display` 中 IPv6 写作 `[addr]:port`，带 scope 时写作 `[fe80::1%2]:80` |
| `SocketAddr.resolve(host: String, port: UShort): Result<Array<SocketAddr>, NetError>` | companion 函数；共享借用 `host`，同步阻塞地向宿主解析器查询，见下文主机名解析；返回的每个地址都带上 `port`，成功时数组非空 |
| `TcpListener.bind(addr: SocketAddr): Result<TcpListener, NetError>` | companion 函数；端口 0 由宿主分配；IPv6 监听显式设为仅 IPv6，不依赖宿主默认；失败时不留下描述符 |
| `TcpListener.localAddr(): Result<SocketAddr, NetError>` | 借用接收者；返回宿主实际绑定的地址与端口；宿主报告非零 scope 的 IPv6 地址以 `IpAddr.V6Scoped` 返回，不静默丢弃 |
| `TcpListener.accept(): Result<TcpStream, NetError>` | 借用接收者；阻塞等待一个连接；新流持有独立的释放凭据，关闭监听器不影响已接受的流；不额外返回对端地址 |
| `TcpListener.close(): Result<Unit, NetError>` | `own` 接收者，见下文资源合同 |
| `TcpStream.connect(addr: SocketAddr): Result<TcpStream, NetError>` | companion 函数；阻塞连接一个数字地址；成功交付唯一流 owner，失败不交付描述符 |
| `TcpStream.connectHost(host: String, port: UShort): Result<TcpStream, NetError>` | companion 函数；先按 `SocketAddr.resolve` 解析，再按返回顺序逐个做一次阻塞连接，第一个成功的连接交付唯一流 owner，之后的地址不再尝试；失败的尝试不留下描述符 |
| `TcpStream.read(inout buffer: Array<UByte>): Result<Int, NetError>` | 借用流；调用写 `stream.read(&buffer)`，`buffer` 须是可独占借用的已初始化可变位置；只写元素，不移动、替换或改变数组长度 |
| `TcpStream.write(bytes: Array<UByte>): Result<Int, NetError>` | 借用流并共享借用数组；返回本次交给宿主的字节数 |
| `TcpStream.writeAll(bytes: Array<UByte>): Result<Unit, NetError>` | 借用流并共享借用数组；继续发送未完成的后缀，直到全部交给宿主或出错 |
| `TcpStream.read(inout buffer: Array<UByte>, start: Int, end: Int): Result<Int, NetError>`、`write(bytes: Array<UByte>, start: Int, end: Int): Result<Int, NetError>`、`writeAll(bytes: Array<UByte>, start: Int, end: Int): Result<Unit, NetError>` | 区间重载，见下文区间读写：`read` 只写 `buffer[start, start + n)`（`0 ≤ n ≤ end - start`），区间外元素不变；`write` 只发送 `bytes[start, end)`，返回从 `start` 算起交给宿主的字节数；`writeAll` 发送到 `end` 或出错，Err 时的前缀规则同 `writeAll` |
| `TcpStream.shutdownWrite(): Result<Unit, NetError>` | 借用流；只关闭写方向，不消费 owner，不代替 close |
| `TcpStream.localAddr()`、`TcpStream.peerAddr()`：`Result<SocketAddr, NetError>` | 借用流；读取宿主报告的本端与对端端点，scope 规则同 `TcpListener.localAddr` |
| `TcpStream.close(): Result<Unit, NetError>` | `own` 接收者，见下文资源合同 |
| `UdpSocket.bind(addr: SocketAddr): Result<UdpSocket, NetError>` | companion 函数；创建未连接的数据报 socket 并绑定数字地址；端口 0 由宿主分配；IPv6 显式设为仅 IPv6；不设地址复用，端点已被占用时报 AddressInUse；失败时不留下描述符 |
| `UdpSocket.localAddr(): Result<SocketAddr, NetError>` | 借用接收者；返回宿主实际绑定的地址与端口，scope 规则同 `TcpListener.localAddr` |
| `UdpSocket.sendTo(bytes: Array<UByte>, addr: SocketAddr): Result<Unit, NetError>` | 借用 socket 并共享借用数组；把整个数组作为一个数据报交给宿主，不短发、不分片续发；空数组发出零长度数据报 |
| `UdpSocket.sendTo(bytes: Array<UByte>, start: Int, end: Int, addr: SocketAddr): Result<Unit, NetError>` | 区间重载；把 `bytes[start, end)` 作为一个数据报，其余同 `sendTo`；空区间发出零长度数据报 |
| `UdpSocket.receiveFrom(inout buffer: Array<UByte>): Result<Datagram, NetError>` | 借用 socket；调用写 `socket.receiveFrom(&buffer)`，`buffer` 须是可独占借用的已初始化可变位置；阻塞到取走一个数据报；只写元素，不移动、替换或改变数组长度 |
| `value class Datagram(val count: Int, val source: SocketAddr, val truncated: Boolean)` | 接收结果：`count` 为写入数组的字节数，`source` 为发送方端点，`truncated` 表示原报文比数组长、超出部分已丢弃；自动满足 `Equatable`，不实现 `Display`；构造器公开，用户构造的值不受上述约束 |
| `UdpSocket.close(): Result<Unit, NetError>` | `own` 接收者，见下文资源合同 |
| `ConnectedUdpSocket.connect(peer: SocketAddr): Result<ConnectedUdpSocket, NetError>` | companion 函数；按 `peer` 的地址族创建数据报 socket（IPv6 显式设为仅 IPv6），一次宿主连接同时完成本地绑定（通配地址、宿主分配端口）与设定对端；不发出任何报文，成功不表示对端存在；失败时不留下描述符 |
| `ConnectedUdpSocket.send(bytes: Array<UByte>)`、`send(bytes: Array<UByte>, start: Int, end: Int)`：`Result<Unit, NetError>` | 借用 socket 并共享借用数组；把整个数组或 `bytes[start, end)` 作为一个数据报发往对端，整报语义、空数组与上限同 `UdpSocket.sendTo` |
| `ConnectedUdpSocket.receive(inout buffer: Array<UByte>): Result<Datagram, NetError>` | 借用 socket；调用写 `socket.receive(&buffer)`；只接收来自对端的数据报，截断、空报文、空数组与 Err 时数组规则同 `UdpSocket.receiveFrom`，`source` 恒为对端 |
| `ConnectedUdpSocket.peerAddr()`、`ConnectedUdpSocket.localAddr()`：`Result<SocketAddr, NetError>` | 借用接收者；读取宿主报告的对端与本端端点，scope 规则同 `TcpListener.localAddr` |
| `ConnectedUdpSocket.close(): Result<Unit, NetError>` | `own` 接收者，见下文资源合同 |
| `TcpStream.connect(addr: SocketAddr, timeout: Duration)`、`TcpStream.connectHost(host: String, port: UShort, timeout: Duration)`、`TcpListener.accept(timeout: Duration)`：`Result<TcpStream, NetError>` | 带时限重载，`Duration` 即 `koven.time.Duration`（`10.milliseconds` 等构造入口是扩展属性，须显式 import `koven.time`），见下文超时：时限内未建立连接（connect／connectHost，尚在进行的尝试被放弃、描述符已关闭，不交付 owner；connectHost 的时限覆盖解析与全部尝试）或没有连接可取（accept，不取走连接，监听器照常可用）时返回 TimedOut |
| `SocketAddr.resolve(host: String, port: UShort, timeout: Duration)`：`Result<Array<SocketAddr>, NetError>` | companion 带时限重载，见下文超时：时限内解析未完成时返回 TimedOut、不交付地址；时限内完成时结果同无时限 `resolve` |
| `TcpStream.read(inout buffer: Array<UByte>, timeout: Duration)`、`write(bytes: Array<UByte>, timeout: Duration)`：`Result<Int, NetError>`；`writeAll(bytes: Array<UByte>, timeout: Duration)`：`Result<Unit, NetError>`；三者的区间形态在 `timeout` 前多 `start: Int, end: Int`（如 `stream.read(&buffer, start, end, timeout)`） | 带时限重载，见下文超时：`read` 在时限内没有数据、EOF 或错误时返回 TimedOut；`write` 一旦有进度即返回 `Ok(n)`（短写合法），时限内无进度才返回 TimedOut；`writeAll` 的时限覆盖整个调用；区间形态的区间规则同上文区间重载 |
| `UdpSocket.receiveFrom(inout buffer: Array<UByte>, timeout: Duration)`、`ConnectedUdpSocket.receive(inout buffer: Array<UByte>, timeout: Duration)`：`Result<Datagram, NetError>` | 带时限重载，见下文超时：时限内没有（来自对端的）报文时返回 TimedOut，不取走报文 |
| `UdpSocket.sendTo(bytes: Array<UByte>, addr: SocketAddr, timeout: Duration)`、`sendTo(bytes: Array<UByte>, start: Int, end: Int, addr: SocketAddr, timeout: Duration)`、`ConnectedUdpSocket.send(bytes: Array<UByte>, timeout: Duration)`、`send(bytes: Array<UByte>, start: Int, end: Int, timeout: Duration)`：`Result<Unit, NetError>` | 带时限重载，见下文超时：时限内无法把整个数据报交给宿主时返回 TimedOut，该报文没有发出；整报、区间与零长度规则同无时限接口 |

`TcpListener`、`TcpStream`、`UdpSocket` 与 `ConnectedUdpSocket` 是 MoveOnly 资源类型，按[词法作用域析构](10-ownership-borrowing-drop.md)与资源聚合
规则清理，不采用最后使用点关闭。用户源码不能构造、复制或解构它们，也取不到底层描述符；标准库以编译器
内建、不可伪造的释放凭据持有描述符，显式 close 与析构共享这一凭据，宿主 close 至多调用一次。

- `close()` 的 Ok 与 Err 都消费接收者；之后的使用与再次 close 在编译期拒绝（L0131），活动借用期间
  close 同样拒绝（L0135）。Result 来自宿主实际关闭；失败不交回描述符，也不重试（描述符数字可能已被复用）。
  关闭流只关闭本端 owner，不承诺对端收到全部数据，也不等于应用层确认。
- 未显式 close 的 owner 在作用域结束时尽力关闭并丢弃错误，不 abort、不输出。字段、可空值与容器中的
  owner 沿用现有资源聚合清理；本版不承诺从字段移出后单独取得关闭结果。
- 创建、绑定、连接或接受连接过程中任一步失败时，尚未发布的描述符在返回 Err 之前关闭；Err 不携带描述符。

**地址。** 除 `SocketAddr.resolve` 与 `TcpStream.connectHost` 外，所有接口只接受数字地址；不自动切换地址族，
不自动建立 IPv4-mapped 连接；传入的数字地址决定地址族，解析得到的地址与用户直接构造的值没有区别。端口 0
只用于绑定时分配本地端口；连接应使用 `localAddr()` 返回的实际端口。

**IPv6 scope。** `IpAddr.V6Scoped` 是带区域编号（RFC 4007 zone index）的 IPv6 地址，`scope` 即宿主的数字接口编号，
不保存接口名；它属于 IPv6 地址族，与 `V6` 绑定的 socket 收发不算地址族不一致。`V6` 与 `V6Scoped` 是不同的值：
`fe80::1`、`fe80::1%1`、`fe80::1%2` 两两不相等。作为 bind、connect、`ConnectedUdpSocket.connect` 与 `sendTo` 的输入，
`V6Scoped` 只用于链路本地单播地址 `fe80::/10` 且 `scope` 非零；`scope` 为 0 的 `V6Scoped`、不在 `fe80::/10` 内的
`V6Scoped`（含组播地址）与不带 scope 的 `fe80::/10` 地址返回 InvalidInput，`endpoint` 为该地址，不调用宿主。
`scope` 指向不存在的接口时由宿主报错，接口不存在一类的错误归 AddressNotAvailable，本版不保证两宿主报告同一 kind。
作为输出，宿主报告非零 scope 时 `localAddr`、`peerAddr` 与接收的 `source` 返回 `V6Scoped`，scope 为 0 时返回 `V6`，
标准库不改写宿主给出的 scope。flowinfo 发送时为 0、接收时忽略；本版没有地址文本解析与接口名查询。

**主机名解析。** `SocketAddr.resolve` 与 `TcpStream.connectHost` 只做正向解析，经宿主系统解析器完成，不自带 DNS
客户端；hosts、DNS 与名字服务配置由宿主负责。主机名为空、超过 253 字节（末尾带一个点时允许 254 字节）、以 `[`
开头、含 NUL 或含非 ASCII 字节（国际化域名须由调用方转为 `xn--` 形式）时返回 InvalidInput，`endpoint` 为 null，
不调用宿主；数字字符串与其他名字原样交给宿主，宿主接受哪些非标准数字写法、大小写与末尾点由宿主决定。

- 结果顺序为宿主给出的顺序，标准库不重排；IPv4 与 IPv6 都可能出现，不能假定某一族在前，也不能假定 `localhost`
  两族都有。重复地址只保留第一次出现的位置，最多返回前 64 个不同地址，其余丢弃、不报错；不按地址族过滤。
  带非零 scope 的结果与不可表示的条目被跳过，一个也不剩时返回 Unsupported；IPv4-mapped 结果按 `V6` 原样返回。
- `connectHost` 按解析顺序逐个尝试，不做并行连接或 Happy Eyeballs；不带 scope 的 `fe80::/10` 结果按上文记为一次 InvalidInput 尝试、不调用宿主。全部失败时返回最后一次尝试的错误，`kind`、描述与 `endpoint`（该地址）取自这次尝试；解析阶段失败时 `endpoint` 为 null。无时限时总耗时为解析与各次连接耗时之和。
- 无时限的解析同步阻塞、不可中途打断，没有超时或取消，宿主解析器自身的重试可能长达数十秒；带时限的 `resolve` 与 `connectHost` 见下文超时。可在多个线程中同时调用。本版不定义反向解析、规范名、SRV 等记录、服务名、解析缓存与按名字的 bind／sendTo，也不保证 mDNS（`.local`）行为。

**读。** TCP 没有消息边界。对于非空数组，`Ok(n)` 满足 `0 ≤ n ≤ buffer.size`，只覆盖前 `n` 个元素，其余
元素不变；短读合法。非空数组上的 `Ok(0)` 表示对端已有序结束写方向，且此前排队的字节已读尽；连接重置
返回 Err，不当作 EOF。空数组直接返回 `Ok(0)`，不调用宿主，也不检查 EOF。Err 时调用方数组不变；这不承诺
网络侧读状态可回滚。

**写与全写。** 空数组上的 `write` 返回 `Ok(0)`、`writeAll` 返回 `Ok(Unit)`，都不调用宿主，也不是连接存活
检测。非空数组上的 `write` 可以短写；成功必有正进度，宿主报告零进度时返回 Err。对端断开不保证下一次写
立即失败；宿主报告发送失败时返回普通 Err，进程不因 SIGPIPE 终止。`writeAll` 只推进已确认成功的字节数，
每次只提交剩余后缀；Err 时可能已有前缀交给宿主，返回值不含该长度，调用方不能据此整块重发，也不能假定
数据已到达对端。需要续发进度时用 `write` 自行累计成功返回值，或使用下文的区间重载。

**区间读写。** `TcpStream.read`／`write`／`writeAll`、`UdpSocket.sendTo` 与 `ConnectedUdpSocket.send` 各有一个
半开区间 `[start, end)` 重载，约定与 `String.sliceBytes(start, end)` 相同，原接口不变；调用可写命名实参，例如
`stream.writeAll(buffer, start = 0, end = n)`。`0 ≤ start ≤ end ≤ size` 不成立时返回 InvalidInput（描述为
`invalid byte range`），`operation` 同原接口，不调用宿主、不读写数组任何元素；`sendTo` 区间重载的区间检查先于
目标端口与地址检查，`endpoint` 仍为目标地址，其余区间重载的 `endpoint` 为 null。空区间沿用空数组语义：TCP
`write` 返回 `Ok(0)`、`writeAll` 返回 `Ok(Unit)`、`read` 返回 `Ok(0)`，都不调用宿主、不检查 EOF；UDP 空区间发出
零长度数据报。区间重载的借用模式与原接口相同，不承诺零复制或无分配。UDP 接收没有区间重载，仍写数组前缀。

**半关闭。** `shutdownWrite()` 成功后流仍可读；之后发送非空数据返回 Err，不会重新开启写方向。已交给宿主的字节不由本调用回滚，对端读尽已有数据后才观察到有序 EOF。本版不保证重复调用 `shutdownWrite()` 返回 Ok。

**UDP 地址与目标。** `UdpSocket` 是未连接模式：每次 `sendTo` 显式给出目标，`receiveFrom` 接收发往本端点的任意来源。`sendTo` 的目标地址族必须与 socket 的绑定地址族一致，不一致返回 InvalidInput，不调用宿主；目标端口 0同样返回 InvalidInput，不调用宿主。仅 IPv6 的 socket 收不到 IPv4 报文，`source` 也不会是 IPv4-mapped 形式。本版不定义发往组播地址、广播地址、未指定地址（`0.0.0.0`、`::`）或 IPv4-mapped 地址的结果，也不保证两宿主一致。

**数据报发送。** `sendTo` 成功表示整个数组已作为一个数据报交给宿主；宿主报告少于数组长度的计数时返回 Err（Other），不补发尾部。空数组是合法的零长度数据报，会调用宿主并真的发出，这与 TCP 的空写不同。成功不表示对端收到：UDP 可能丢失、重复或乱序，接收方缓冲区满时宿主静默丢弃；需要确认、重传或顺序时由应用协议负责。本版不公开数据报上限常量；超过宿主上限的数据报整报不发，返回 InvalidInput（描述为 `datagram too large`）。上限随宿主与地址族不同，可移植程序应使用远小于 65507 字节的报文。未连接模式不报告目标不可达：发往无人监听的端口通常仍返回 Ok。

**已连接 UDP。** `ConnectedUdpSocket` 与 `UdpSocket` 之间没有转换：已连接 socket 没有 `sendTo`／`receiveFrom`，未连接 socket 也不能事后连接；本版没有断开、改连或指定本地端点的形状。`peer` 的端口为 0 时返回 InvalidInput（描述为 `peer port is 0`），不调用宿主；对端为组播、广播、未指定或 IPv4-mapped 地址时的结果本版不定义。已连接 socket 只交付来自对端的数据报，其他来源的报文由宿主丢弃；绑定与连接在同一次宿主调用中完成，不会收到连接之前排队的第三方报文。过滤不是认证：来源地址可被伪造。发送的整报、零长度与上限规则同 `sendTo`。

与未连接模式不同，已连接 socket 可能报告对端不可达：此前发往对端的报文被拒绝后，之后的某一次 `send` 或
`receive` 可能返回 ConnectionRefused。该错误是异步提示：不对应某个特定报文，至多报告一次，不取走数据报、
数组不变，报告后 socket 仍可继续使用；阻塞中的 `receive` 会被它唤醒。宿主不保证报告，因此它不能证明对端不存在，没有收到它也不表示对端收到了报文。对端不回复且宿主未报告拒绝时，无时限的 `receive` 永远阻塞；需要时限时用下文超时中的重载。

**数据报接收。** 每次成功的 `receiveFrom` 恰好取走一个数据报，报文边界保留：两次发送对应两次接收，不合并、不拆分。没有 EOF 概念，对端关闭不可观察。对于非空数组，`Ok(d)` 满足 `0 ≤ d.count ≤ buffer.size`，只覆盖前
`d.count` 个元素，其余元素不变：

- 报文长度不超过数组长度时，`count` 为报文长度，`truncated` 为 false；恰好填满不是截断。
- 报文长度超过数组长度时，`count` 为 `buffer.size`，`truncated` 为 true，超出部分已丢弃、不能再读到；下一次
  接收得到下一个完整报文。本版不报告原报文长度。
- 零长度报文得到 `Ok(Datagram(0, source, false))`；`count == 0` 只表示收到空报文，不是 EOF。

空数组上的 `receiveFrom` 返回 InvalidInput，不调用宿主，也不取走任何报文，之后用非空数组仍能收到原报文；这与TCP 空读返回 `Ok(0)` 有意不同。`source` 是宿主在同一次调用中报告的发送方端点，不另做地址查询，也不校验来源是否可信：UDP 来源可被伪造，需要认证时由协议负责。

Err 时调用方数组不变，唯一例外是宿主已取走报文、但结果无法交付的情况：来源不是 IPv4／IPv6 地址族时返回Unsupported；宿主报告的来源地址长度不足或计数超过数组长度时返回 Other。这三种只在宿主行为异常时出现，此时该报文已丢失、不能放回队列，数组前缀可能已被覆盖；带非零 scope 的 IPv6 来源以 `IpAddr.V6Scoped` 正常交付。无时限的 `receiveFrom` 在没有报文到达时永远阻塞：报文丢失、对端退出或无人发送都不会让它返回；带时限的重载见下文超时，本版没有取消或非阻塞模式。

**超时。** 上表十六个带 `timeout: Duration` 的重载与同名无时限接口的合同相同，只多一个时限；无时限接口不变，仍可能永远阻塞，没有表示「无限」的 `Duration`。每次调用开始时按单调时钟取「现在 + timeout」为唯一截止时间，宿主中断、虚假就绪、`writeAll` 的中间短写与 `connectHost` 换下一个地址都不重置它；返回 TimedOut 时单调时钟上至少已过去 `timeout`，晚多少不保证（受调度、宿主计时粒度与负载影响，不是实时保证），不足 1 毫秒按 1 毫秒等待。`timeout` 为零或负时立即返回 TimedOut，不调用宿主（`resolve` 与 `connectHost` 也不解析；零不表示无限，与 POSIX `SO_RCVTIMEO` 相反）；任何可表示的时长都合法，超过宿主单次等待上限时由标准库分段等待，调用方不可见。系统挂起期间是否计时本版不定义。输入规则先于时限检查，同无时限接口：TCP 空读或空区间读返回 `Ok(0)`、空写返回 `Ok(0)`／`Ok(Unit)`，空接收数组、越界区间、UDP 目标端口 0、不合法的 scope 与不合法的主机名返回 InvalidInput，都不等待、不调用宿主；UDP 的空数组或空区间是合法报文，时长为正时照常发出零长度数据报。时限只约束本端等待多久，不通知对端、不发送任何额外报文。带时限的 `resolve` 在后台线程向宿主解析器查询，调用方只等到截止时间：时限内完成时结果与无时限 `resolve` 相同；到期返回 TimedOut，`operation` 为 `SocketAddr.resolve`，`endpoint` 为 null。宿主查询不可取消：被放弃的那次查询在后台继续，直到宿主解析器自行放弃，随后自行释放；仍在运行的被放弃查询达到 64 个（软上限，并发调用可能短暂超出）时，新的带时限解析（含 `connectHost` 的）返回 Other（描述为 `too many pending host lookups`），不发起查询。`connectHost` 的截止时间在解析之前取、覆盖整次调用：解析按上述规则受同一截止时间约束，到期返回 TimedOut、`endpoint` 为 null、不连接；之后按解析顺序尝试，每次尝试分到「剩余时间 ÷ 剩余地址数」，最后一个地址得到全部剩余时间；某次尝试超时或失败而后面还有地址时继续下一个；轮到某个地址时已到期（含解析结束时已到期），该地址记为一次 TimedOut、不调用宿主，不再尝试后面的地址；全部失败时返回最后一次尝试的错误，`endpoint` 为该地址。

TimedOut 不消费 owner，不撤销已交给宿主的字节，也不使后续调用失败：`connect` 与 `connectHost` 不交付 owner，重试须重新调用；`accept` 未取走连接，之后到达或已排队的连接由下一次 `accept` 取得；`read` 数组（区间内外）不变、未消费字节，之后到达的数据按原次序由下一次读取得到；`write` 未发送任何字节，流照常可用；`writeAll` 可能已有（区间的）前缀交给宿主、长度不报告，流仍是有效 owner，但应用协议通常已无法续接，建议关闭；`receiveFrom` 与 `ConnectedUdpSocket.receive` 未取走报文、数组不变，之后到达的报文由下一次接收得到（已连接 socket 上非对端来源的报文仍被宿主丢弃，不结束等待）；`sendTo` 与 `send` 未发出该报文（数据报不可分），socket 照常可用；`resolve` 不交付地址，被放弃的查询只按上述上限影响之后的带时限解析。至此 `koven.net` 每个可能阻塞的调用都有带时限重载。

`koven.net.NetErrorKind` 独立于 `IoErrorKind`，本版公开十一个 case：InvalidInput、AddressInUse、
AddressNotAvailable、PermissionDenied、Unsupported、Other、ConnectionRefused、ConnectionReset、BrokenPipe、HostNotFound 与 TimedOut。ConnectionRefused 表示目标端点拒绝连接，在已连接 UDP 上表示此前发往对端的报文被拒绝；ConnectionReset 表示对端重置连接，BrokenPipe 表示向写方向已关闭（本端 `shutdownWrite` 或对端断开）的连接发送数据；HostNotFound 表示宿主解析器明确答复没有这个名字或这个名字没有可用地址，不承诺名字真的不存在（某些网络对一切名字都如此答复）。TimedOut 只表示调用方给定的时限已到期（描述为 `timed out`），资源照常可用。中止、未连接、主机或网络不可达及宿主自行报告的超时（如连接重试耗尽、已建立连接的重传超时，那时连接已失效）等未归类的宿主错误为 Other；解析暂时失败、名字服务器失败、内存不足等其余解析错误也为 Other，描述各异，解析失败的描述附上主机名只为便于阅读。普通MoveOnly class `NetError(kind: NetErrorKind, operation: String, endpoint: SocketAddr?, description: String)` 提供同名公开只读字段、普通构造器与 `Display`。`operation` 是公开接口全名，例如 `TcpStream.writeAll`（其内部发送失败也归到 `writeAll`）；`endpoint` 在 bind 与 connect（含带时限的 connect 与 `ConnectedUdpSocket.connect` 的对端）失败时为请求地址，在
`UdpSocket.sendTo` 失败时为目标地址，在 `TcpStream.connectHost` 连接阶段全部失败时为最后一个尝试的地址，其余接口
（含 `SocketAddr.resolve` 与 `connectHost` 的解析阶段）为 null。UDP 不新增 case：端点已被占用为 AddressInUse，
非本机地址为 AddressNotAvailable，目标端口 0、地址族不一致、数据报超过宿主上限与空接收数组为 InvalidInput，宿主
拒绝权限为 PermissionDenied，无法表示的来源为 Unsupported，其余为 Other。未连接 UDP 不以 ConnectionRefused、
ConnectionReset 或 BrokenPipe 报告对端状态；宿主若仍在发送或接收时报告连接拒绝、重置或断管，分别归为这三个
case，调用方不能据此判断对端是否存在。原始 errno 与描述文本不是分支合同；后续版本按两宿主证据可能追加 case，
对 `NetErrorKind` 的穷尽 `when` 应保留 `else`。

## 用户项目测试

```text
kovenc [--message-format=human|json] test --project <project.toml> [--filter <text>] [--list] [--test-timeout <seconds>]
kovenc [--message-format=human|json] test --workspace <project.toml> --member <name> [--filter <text>] [--list] [--test-timeout <seconds>]
```

每个选项至多一次。manifest 必须显式提供，每例时限为十进制正整秒，默认 60；筛选文本须为非空 UTF-8。无效参数退出 2。

每次调用只测试一个项目，两种入口互斥。

- `--project` 选择该 manifest 的 `[project]`，允许本地依赖。同时声明 `[workspace]` 时选择根项目，只有 `[workspace]` 时报告项目错误。
- `--workspace` 必须用 `--member` 指定一个成员，沿用 `build/run` 的成员选择规则。省略成员为用法错误，不聚合运行整个工作区。

按 [ADR-0046](../adr/accepted/0046-local-source-modules.md) 和 [ADR-0047](../adr/accepted/0047-project-test-roots.md) 一次性装入被测项目的生产根与测试根、传递依赖闭包中各依赖的生产根及测试模式标准源。仅从被测项目的测试根发现测试，缺省或空测试根表示没有测试。普通生产命令仅编译生产源。

### 测试发现

整单元先通过与 project 检查相同的名称、类型、最终准入与所有权检查。仅从测试根发现有函数体的普通顶层具名函数，名称须以 `test` 后接 ASCII 大写字母或下划线开头。必须有函数体、public（含默认）或 internal、非泛型、零参数，返回 Unit 或满足[进程入口](#process-shape-与选择失败)的内建 Result<Unit, E>。命名命中但形状或可见性无效时报告声明位置，退出 2。生产源的同名重载、成员和普通辅助函数不参与发现。所有候选均须合法，限定名不得重复；先验证全部候选再用区分大小写的限定名字面子串筛选，按限定名 UTF-8 字节序输出，默认包只用函数名。

列表和执行消费同一输入快照、测试声明身份和进程形状。列表只检查和列举，执行时逐例构建并运行独立进程。测试源属于被测项目，遵守同一项目的 internal 和文件级 private 规则，跨项目访问遵守[项目可见性](02-names-files-packages.md#跨文件可见性)。测试限定名和声明位置不添加项目名或工作区前缀。声明位置为 root identity 加逻辑路径，行和 Unicode scalar 列均从 1 起，指向函数名。

### 测试模式断言

显式 import `koven.test` 的下列函数。它们使用普通 Koven 借用参数；只有测试模式装入这份标准源。

| 函数 | 合同 |
|---|---|
| `fail(message: String): Nothing` | 以 `assertion failed: ` 加 message 调用 error |
| `assertTrue(condition: Boolean, message: String): Unit`、`assertFalse(condition: Boolean, message: String): Unit`、`assertTrue(condition: Boolean): Unit`、`assertFalse(condition: Boolean): Unit` | 条件与期望不符时调用 fail；无消息重载使用 `"expected true"` / `"expected false"` |
| `assertEquals(expected: T, actual: T): Unit`、`assertNotEquals(unexpected: T, actual: T): Unit` | Int、Long、Boolean、Char、String 各一具体重载；失败时显示 expected/unexpected 与 actual |
| `fun <T : Equatable> assertEqualValues(expected: T, actual: T, message: String): Unit`、`fun <T : Equatable> assertNotEqualValues(unexpected: T, actual: T, message: String): Unit` | 相等性判定与预期不符时以给定消息失败 |
| `fun <T : Display> assertDisplayEquals(expected: String, actual: T): Unit` | 比较显示文本，失配时显示期望文本与实际文本 |
| `fun <T> assertNull(actual: T?): Unit` | 非空时调用 `fail("expected null")` |
| `fun <T> assertNotNull(actual: T?): Unit` | 为空时调用 `fail("expected non-null")` |
| `fun <T, E> assertOk(actual: Result<T, E>): Unit` | 为 Err 时调用 `fail("expected Ok")` |
| `fun <T, E> assertErr(actual: Result<T, E>): Unit` | 为 Ok 时调用 `fail("expected Err")` |

后四个断言只观察可空值是否为 null 或内建 Result 的分支，不抽取、比较或显示载荷。断言成功后调用方可继续使用原值。

### 测试进程与报告

子进程从被测项目的 manifest 所在目录运行，继承环境、空 stdin、无程序参数。每例从启动到直接子进程退出且两条输出管道收完为止计时。超时终止该进程组，继续下一例；用户 SIGINT/SIGTERM 则终止套件，回收子进程并清理临时产物。每个流持续排空，保留前 65,536 字节，分别标记截断。退出 0 为 passed，Result 入口正常退出 1 为 returned-error，调用 `exitProcess` 结束为 exited（v0.90，按测试是否正常完成判定，不看退出码），SIGABRT 为 aborted，其余非零或信号为 crashed。监督器触发时限优先记 timeout。状态判定不读用户输出。失败包含测试声明位置及捕获输出；库中 error 的原始 abort 位置仍属于库。

默认逐项输出人类结果及计数。JSON 模式在 stdout 发 JSON Lines，逐条带 `schema="koven.test-event"`、整数 `version=1`。诊断和宿主错误走 stderr；语言诊断复用现有 human/JSON 机制。下列字段均必需：

| event | 字段 |
|---|---|
| listed | name、location（path、line、column） |
| test | name、location、outcome、duration_ms（非负整毫秒）、exit_code、signal（直接子进程的退出码或信号数，另一项为 null）、timeout_seconds（仅 timeout 填正整秒，其余 null）、stdout、stderr、stdout_truncated、stderr_truncated；流以 UTF-8 解码，非法序列替换为 U+FFFD |
| summary | mode（list/run）、status、selected、filtered_out、passed、failed、not_run。selected = passed + failed + not_run |

v0.90 起 test 事件的 outcome 增加取值 `exited`；这是对既有取值集合的追加，`version` 仍为 1，消费方应把未知 outcome 视为失败。

选集确定后发出一个终结 summary。列举成功为 listed、退出 0；执行无选中为 no-tests、退出 1；所有选中通过为 passed、退出 0；有完成用例失败为 failed、退出 1。逐例的编译、发射、链接、启动或监督故障为 error、退出 2，已有诊断按原格式写出。中断为 interrupted、退出 128 加信号编号。中断或工具故障时，已发布结果保留，尚无终态的测试计入 not_run。选集确定前不发 stdout 事件；语言诊断退出 1，选择、项目及 usage 错误退出 2，中断同样退出 128 加信号编号。
