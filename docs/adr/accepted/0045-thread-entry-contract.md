# ADR-0045：受限线程的单态化入口契约

> **性质**：架构决策记录 · **状态**：accepted · **读取时机**：设计或审查 T1（`koven.concurrent`）的 lowering、运行时与 ABI 时 · **唯一真源**：本 ADR

## 状态

accepted

## 接受依据

2026-12-09 用户明确确认“接受并开始 T1”：T1 按具体闭包单态化入口，C ABI/POSIX 只是平台层的一种策略，
不引入运行时类型擦除；实施按本 ADR 的三个切片推进。

2026-12-09 用户给出方向：“从语言设计角度出发，按最佳的来……应该是生成通用 abi 接口？c abi 只是其中一种策略实现？
应该避免擦除式，否则就违背语言设计了”。本 ADR 按此方向起草，待用户确认后转为 accepted。

## 背景

[Guide 13 受限线程](../../guide/13-program-runtime-standard-library.md)已规定语义：
`fun <T> thread(own body: move () -> T): Thread<T>`、`join()`、未 join 析构时隐式 join、无上限多生产者单消费者
channel，以及 join/receive 的可见性。名称由标准 package `koven.concurrent` 显式 import 提供（v0.65）。

[ADR-0034](0034-refine-closures-and-callable-views.md) 第 4 节把 Value 位置的 callable 和
“T1 的 `move (...) -> T` 入口”留待 T1 决定；其 4.1 节的内部 owning 例外明确“不引入线程/挂起、公共类型擦除或
C ABI”。线程需要把 owned 闭包交给另一个 OS 线程执行，必须在这两点上作出长期决定。

## 决策

分三层，语言层与编译器层保持具体类型身份，只有平台层面对不透明指针。

### 1. 语言层：按具体闭包单态化

每个 `thread(move { ... })` 调用点的实参是具体闭包类型 `C`（ADR-0009 的 concrete closure）。编译器把调用实例化为
`thread<T, C>`：静态分派、无 vtable、无擦除的 drop 函数。`Thread<T>` 的公开类型只含 `T`，但每个实例的
lowering 都知道 `C`。函数类型值（只有 `move () -> T` 静态类型、provenance 不可查询）不能作为实参，
按 [Guide 07](../../guide/07-calls-lambdas-closures.md) 报 L0139，因此不存在需要运行时擦除才能处理的输入。

### 2. 编译器层：单态化的线程入口契约

对每个 `(T, C)` 实例，编译器生成：

- **启动包** `StartPacket<T, C>`：堆上分配，持有被移入的闭包环境 `C` 与结果槽 `T?`（布局在编译期确定）。
- **入口函数** `entry<T, C>(packet)`：从包中移出 `C`，调用其 thunk 得到 `T`，写入结果槽，析构 `C` 的剩余部分。
  该函数单态、非泛型，静态恢复全部具体类型。
- **句柄** `Thread<T>`：持有平台线程标识与包指针；`join` 等待结束后移出结果并释放包；
  析构（未 join）同样等待结束，再析构结果并释放包。

channel 同理按 `T` 单态化：`Channel<T>` 的队列元素布局、`send` 的移入与 `receive` 的移出都是具体类型的代码；
共享的只是与 `T` 无关的同步原语（互斥、条件变量、发送端计数、接收端存活标志）。

### 3. 平台层：可替换的线程策略

运行时只暴露与 `T`、`C` 无关的最小接口：`spawn(entry, packet) -> handle`、`join(handle)`，以及 channel 的
锁/条件变量原语。v1 的唯一策略实现是 C ABI 上的 POSIX 线程（入口签名 `void *(*)(void *)`）。
指针只在操作系统边界上是不透明的：入口函数是单态的，在第一条指令处就静态知道包的具体类型。
这不是语言层面的类型擦除——没有可在运行时替换的 invoke/drop 表，也没有对用户可见的擦除类型。
其他策略（如以后的绿色线程或非 POSIX 目标）只需实现同一接口，不改变语言层与编译器层。

### 不变量

- 每个启动包恰好被一个入口函数消费一次；结果恰好被 `join` 或隐式 join 交付或析构一次。
- 闭包环境的所有权在 `thread` 调用点整体移入启动包；调用方此后不再持有任何捕获。
- `Thread<T>` 不满足 `Transferable`；`Sender<T>`/`Receiver<T>` 仅在 `T: Transferable` 时满足。
- 线程创建失败按 Abort 输出合同 abort；v1 不提供 detach，函数返回时它持有的线程均已结束。

## 替代方案

### 方案 A：擦除式胖指针

闭包统一打包为（堆环境 + invoke/drop 函数指针），线程与 channel 用一份通用运行时实现。代码更少，但这是
ADR-0034 已否决的方案 B（统一 heap 环境 + erased drop），会在语言内部引入运行时类型擦除，违背具体身份原则。

### 方案 B：以 C ABI 作为语言级接口

把 `extern "C"` 入口当成语言契约本身。这会让平台策略泄漏到语义层，阻碍以后替换线程实现；本 ADR 只把
C ABI 作为第 3 层的一个策略。

## 后果

收益：

- 与 ADR-0009/0034 的具体闭包身份一致，无运行时擦除；结果与环境的析构由编译期类型决定。
- 平台实现可替换，语言与编译器层不随目标变化。

代价与风险：

- 每个调用点与每个 `T` 各生成一份入口与 channel 代码，代码体积随实例数增长。
- 首次在生成代码中引入并发运行时（互斥、条件变量、原子计数），需要 sanitizer 与压力测试覆盖。

## 实施切片

1. 前端：`koven.concurrent` 标准源声明、类型环境绑定、`move` 闭包与 `Transferable` 检查（`kovenc check`）。
2. 线程：启动包、入口函数、`join` 与隐式 join 的 lowering，POSIX 策略。
3. channel：单态队列、`send`/`clone`/`receive` 与端点析构。

## 关联

- 修订 [ADR-0034](0034-refine-closures-and-callable-views.md) 第 4 节中“T1 的 `move (...) -> T` 入口届时一并决定”，
  以及 4.1 节“不引入线程/C ABI”在 T1 范围内的适用性；ADR-0034 其余决定不变。
- 依据 [ADR-0009](0009-concrete-closure-internal-abi.md) 的具体闭包内部 ABI。
