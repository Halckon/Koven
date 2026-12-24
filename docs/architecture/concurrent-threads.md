# koven.concurrent 线程表面

> **性质**：实现事实 · **状态**：current · **读取时机**：修改 `koven.concurrent` 名称、`Thread`/`Sender`/`Receiver` 类型身份或线程与 channel 检查时 · **唯一真源**：frontend 名称/类型检查代码与测试

语言规则见 [Guide 13 受限线程](../guide/13-program-runtime-standard-library.md#线程channel-与-move-closure)；
长期决策见 [ADR-0045](../adr/accepted/0045-thread-entry-contract.md)；交付见 [SPEC-0915](../archive/specs/0915-thread-frontend.md)、[SPEC-0917](../archive/specs/0917-channel-frontend.md)、
[SPEC-0918](../archive/specs/0918-thread-lowering.md)、[SPEC-0919](../archive/specs/0919-channel-lowering.md)。

- **名称**：`Thread`、`Sender`、`Receiver` 与原语 `concurrentThreadSpawn`、`concurrentChannelOpen` 是不进入全局查找的
  隐藏外部符号（`ConcurrentSymbols`）。宿主授权的
  `koven/concurrent/concurrent.ko`（按实际 `SourceId`）所在 package 经 exact、wildcard 或同 package 查找导出
  三个类型（`names/export.rs`）：同 package 内导出优先、同名源码顶层声明报 L0150；其余文件按
  automatic/exact 声明 → exact 导出 → wildcard 查找，exact 冲突报 L0150、wildcard 歧义报 L0151，都在内建
  环境之前。原语只在该源内解析。未授权的同名 package 不获得导出。
- **thread**：授权源以普通泛型签名声明 `thread`；推导与 `Transferable` 上界复用泛型调用路径。unit 调用候选只对
  授权源中的这一声明和 `Sender.send` 的 value 形参加跨线程 effect，L0139 复用既有 capture 检查；
  `::name` 及其 `val` 别名没有环境，可直接交付。
- **Thread<T>**：`IntrinsicTypeConstructor::Thread`，MoveOnly、不可转移、确定不满足 Equatable，资源分类见
  [资源生命周期](resource-deinit.md)。`join()` 由 `thread_join_receivers` 发布按值消费的接收者，最终准入与所有权
  合同复用 `Box.unbox` 的接收者路径。
- **channel**：授权源声明 `value class Channel<T>` 与 `channel()`；原语以显式类型实参定型为该 `Channel<T>`
  （`checker/channel.rs`）。`Sender<T>`/`Receiver<T>` 为 MoveOnly、非资源、`Transferable` 随 `T`、确定不满足
  Equatable、不可构造。`send`/`clone`/`receive` 由 `calls/channel_members.rs` 产出 External 目标、借用接收者的
  普通候选，成员符号名含 `.`（`Sender.send` 等），只按接收者类型选择。
- **线程 lowering**（切片 2）：目标为源码声明且 `crosses_thread()` 的实参识别受信 `thread` 调用点（`ssa/thread_spawn.rs`），
  `send` 的目标是 External，不进入该路径；
  规划器跳过 `thread` 函数体的实例化。资源闭包须匹配已派发的跨线程实参、完成的交付与同源闭包进入事实，才能规划返回值的析构。
  refine 在调用点对 lambda 字面量形成具体闭包并生成 `ThreadSpawn`，`join`
  生成 `ThreadJoin`。SSA 类型 `Thread { result }` 布局为 `{size_t 句柄, 启动包指针}`；启动包 `{T 结果槽, C 闭包}`
  的结果槽在偏移 0，每个闭包类型一份单态入口 `koven.thread.entry.tN`。drop glue 即隐式 join：等待、析构结果、
  释放启动包。POSIX 策略位于 `llvm/runtime/thread.rs`；兼容路径对线程调用报 UnsupportedNode。
- **channel lowering**（切片 3）：调用描述符的 `channel_primitive()` 选择 `ChannelOpen`/`ChannelSend`/
  `SenderClone`/`ChannelReceive`。SSA 类型 `ChannelEndpoint { element, end }` 是指向共享状态的指针；共享状态
  `{互斥锁, 条件变量, 发送端计数, 接收端存活, 队首, 队尾}` 与元素类型无关，由内部辅助函数
  `koven.channel.{init,push,pop,retain,release,close}` 维护（`llvm/runtime/channel.rs`）；节点 `{next, T}`
  的读写、被拒绝 send 的值析构与接收端析构时的排空按元素类型单态化。端点接收者只接受名字；
  兼容路径不接 channel。worker_pipeline 原程序所需的可空 String Elvis 由 SPEC-0920 接通，原程序原样通过。
