# SPEC-0919：受限 channel lowering（channel、send、clone、receive 与端点析构）

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `Sender<T>`/`Receiver<T>` 的 SSA 类型、channel 操作、共享状态运行时或端点析构 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4–5 |
| 语言规范 | [Guide 13 受限线程](../../guide/13-program-runtime-standard-library.md#线程channel-与-move-closure) |
| 架构决策 | [ADR-0045](../../adr/accepted/0045-thread-entry-contract.md) 实施切片 3 |
| 路线图 | T1 |
| 前置 Spec | [SPEC-0917](0917-channel-frontend.md)、[SPEC-0918](0918-thread-lowering.md) |

## 目标

`kovenc build`/`run` 编译并执行 `channel<T>()` 按名解构、`Sender.send`/`clone`、`Receiver.receive` 与
端点析构，满足 Guide 13：无容量上限、`send` 不阻塞；接收端已析构时 `send` 返回 `false` 并析构值；
`receive` 阻塞到收到值，全部发送端已析构且队列为空时返回 `null`；`send` 之前的写入对收到该值的
`receive` 之后可见。

## 设计

- **前端事实**：调用描述符新增 `channel_primitive()`，取值为受信 `IntrinsicCallable`
  （`ChannelOpen`/`ChannelSend`/`SenderClone`/`ChannelReceive`），与 `text_primitive()` 同形；后端只凭它
  选择 channel 操作，不按名称识别。
- **SSA 类型** `ChannelEndpoint { element, end: Sender | Receiver }`：MoveOnly、first-class，物理上是指向
  共享状态的指针。`Channel<T>`（授权源中的 value class）的 `Sender<T>`/`Receiver<T>` 字段在运行时布局兜底
  路径中代入实参并取前端已发布的具体类型（`unit_plan/runtime_layout.rs`）。
- **SSA 操作**：`ChannelOpen { channel }` 产生 `Channel<T>` 聚合 `{state, state}`；`ChannelSend { sender, value }`
  借用端点、按值消费元素、结果 Boolean；`SenderClone { sender }` 借用端点；`ChannelReceive { receiver }`
  借用端点、结果为 `T?`。端点操作数可以是值或共享借用（与 `SharedRetain` 相同）。verifier 检查端点侧与
  元素类型（`verify_operation/channel.rs`），所有权效果位于 `verify_ownership/channel.rs`。
- **refine**：`build/channel.rs` 复用 `rc_owner` 取端点；`subset/channel.rs` 准入端点类型与具名接收者
  （局部、绑定、默认借用模式的形参或 move 闭包捕获）；借用模式的 MoveOnly 形参白名单加入端点类型。
  兼容路径（`unit_lower`）不接 channel。
- **析构调度**：没有自身 deinit 的泛型 value class（如 `Channel<T>`）在 deinit 调度中只调度其已解析的具体
  字段（`unit_plan/concrete_types.rs`），因此元素类型带 deinit 时也能排空并析构；其他泛型名义类型仍按原样拒绝。
- **运行时**（`llvm/runtime/channel.rs`）：共享状态 `{互斥锁, 条件变量, 发送端计数, 接收端存活, 队首, 队尾}`
  与 `T` 无关，锁与条件变量按 64 字节不透明存储预留。与 `T` 无关的内部辅助函数 `koven.channel.{init,
  push, pop, retain, release, close}` 负责加锁、链表与计数；只有节点 `{next, T}` 的分配与读写、被拒绝 send
  的值析构和接收端析构时的排空按元素类型单态化。发送端析构递减计数，最后一个发送端唤醒等待者；
  两端都已析构时销毁锁并释放状态。分配或初始化失败按 Abort 合同终止。
- **drop glue 内核门**：新增 `DropGlueTypeKind::ChannelEndpoint`（`FreeAndRecurse`），Kani 枚举同步。

## 非目标

可空 String 的 elvis（`s ?: "x"`，worker_pipeline 原程序依赖，属可空 lowering 缺口）；以字段投影、
临时值或安全调用作为端点接收者；有界 channel、超时与 `try_receive`。

## 已知限制

- 原 `conformance/programs/worker_pipeline` 仍因 `result ?: "missing"` 在原生构建报 UnsupportedNode；
  本片以只把该行改写为等价 if 的程序验收其余全部语义。
- 端点接收者只接受名字；`channel.sender.send(..)` 一类字段投影报结构化不支持。
- 锁与条件变量的返回码只在初始化时检查；加锁、等待与唤醒按 POSIX 默认属性下不会失败处理。
- `verify_ownership/operation.rs` 有界尺寸例外 1002→1008（scripts/rust-size-policy.json）。

## 验收

- `native_cli channel_native` 5 项，单文件与项目入口一致：FIFO 交付与 `clone` 多发送端；全部发送端析构后先
  交付剩余值再返回 null；接收端析构后 send 返回 false；跨线程阻塞 receive 一千个值后由发送端析构结束；
  worker_pipeline 等价改写与 `expected.txt` 逐字节一致；接收端析构时按入队顺序排空并析构带 deinit 的元素，
  被拒绝的值同样析构（析构次数由输出可见）；借用模式端点形参上的 send、clone 与 receive。
- `lang-codegen channel_operation_tests` 4 项：合法的 clone/send/receive 通过 verifier；经接收端 send、
  元素类型不符、receive 结果不是可空元素均被 `OperationContract` 拒绝。
- `lang-codegen-kernel`：drop glue 分类单测与 Kani 枚举覆盖 `ChannelEndpoint`。
- macOS `leaks --atExit`：上述程序 0 泄漏；libgmalloc + MallocScribble 下排空程序正常。
- SPEC-0917 的“构建返回结构化失败”测试由本片取代并删除。
- 独立复审（新上下文）：并发（锁区间、唤醒、release/close 竞态下恰好释放一次）、pthread 存储大小与对齐、
  `T?` 包装（Int、Boolean、Char、Long、Double、class、value class、String）与析构路径均未发现缺陷，压力程序
  多轮无挂起、`leaks` 与 libgmalloc 正常。发现借用模式端点形参上的方法调用被准入拒绝（报 UnsupportedNode），
  已先以失败用例复现再修复；排空测试原先只断言输出，改为以 deinit 输出观察析构次数。
