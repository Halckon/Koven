# SPEC-0917：受限线程 channel 前端（Channel、Sender、Receiver）

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `koven.concurrent` 的 channel 名称、`Sender<T>`/`Receiver<T>` 类型身份或 `send`/`clone`/`receive` 的前端检查 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2–3 |
| 语言规范 | [Guide 13 受限线程](../../guide/13-program-runtime-standard-library.md#线程channel-与-move-closure) |
| 架构决策 | [ADR-0045](../../adr/accepted/0045-thread-entry-contract.md) 实施切片 3 的前端部分 |
| 路线图 | T1 |
| 前置 Spec | [SPEC-0915](0915-thread-frontend.md)、[SPEC-0916](0916-lambda-return-inference.md) |

## 目标

`kovenc check` 接受并检查 Guide 13 的 channel 表面：

```koven
import koven.concurrent.*

fun main() {
    val (sender, receiver) = channel<String>()
    val extra = sender.clone()
    val producer = thread(move { extra.send("hi") })
    val text: String? = receiver.receive()
}
```

## 设计（沿用 2026-12-10 用户裁定：内建类型构造器）

- **类型身份**：`Sender<T>`、`Receiver<T>` 是编译器拥有的内建类型构造器，经授权的 `koven.concurrent`
  导出（与 `Thread` 同一导出与冲突规则）。不满足 `Copyable`、`Equatable`、`Hashable`、`Display`；
  `Transferable` 当且仅当 `T` 满足。二者不可构造（L0143）。
- **非资源**：Sender/Receiver 按普通 MoveOnly 值在最后一次使用后析构（Guide 10 资源定义不含它们）。
  这正是所需语义：`receive()` 在全部发送端析构后返回 `null`，若发送端延迟到作用域末尾析构，
  “持有 sender 的线程循环 receive 到 null”会死锁。
- **`Channel<T>`**：标准源中的 `value class Channel<T>(val sender: Sender<T>, val receiver: Receiver<T>)`，
  按名解构复用既有 value class 规则。
- **`channel`**：标准源 `fun <T> channel(): Channel<T> = concurrentChannelOpen<T>()`；隐藏原语只在授权源内可解析，
  以显式类型实参定型为该源声明的 `Channel<T>`（`checker/channel.rs`）。
- **成员**（内建，借用接收者）：`Sender<T>.send(own value: T): Boolean`（按值消费实参）、
  `Sender<T>.clone(): Sender<T>`、`Receiver<T>.receive(): T?`。由 `calls/channel_members.rs` 按接收者类型产出
  External 目标的普通候选，复用实参映射、类型检查与调用描述符；成员符号名含 `.`，不可按名解析。
  `String.clone` 的专用检查对 `Sender` 接收者让路。未知成员与其他内建类型一致报 L0165。

## 非目标

channel 的 lowering、运行时队列与端点析构（切片 3 后端），线程 lowering（切片 2）。`build` 对使用 channel 的
程序返回结构化失败。

## 已知限制

- 对临时 value class 的字段直接调用方法（如 `channel<Int>().sender.send(1)`）在所有权检查报内部错误
  “invalid compilation-unit argument place”；用户自定义 value class 的 `mk().b.get()` 同样失败，属既有缺口，
  先解构再调用即可。`channel<Int>().sender` 按 Guide 11 报 L0132。
- `Channel<T>` 的 `==` 被接受，继承 value class 相等判定对不可比较字段的既有缺口（含 Rc 字段的 value class 相同）。

## 验收

- `native_cli channel_frontend` 6 项：接收者只借用（多次 send/receive、借用形参、字段端点、具名实参）；wildcard/exact import 下的 Guide 表面（按名解构、clone、send、receive、
  `Sender<String>` 被 move 线程捕获）与 V1 程序 `worker_pipeline` 整体 `check` 通过；未 import 时 `channel`/`Sender`
  报 L0080，`Sender(1)` 报 L0143；`send` 实参类型 L0084、send 后再用 L0131、Receiver 移动后再用 L0131、
  `Sender<Rc<Int>>` 被捕获 L0139、未知成员 L0165；`build -o` 返回后端结构化失败（`native build failed`），无 panic。
- 同时修正 SPEC-0915 的构建测试：原测试未传 `-o`，退出码 2 来自用法错误。
- D10 项目范围夹具：concurrent 源计数 `(3, 0, 1, 0, 1)`；`standard_environments` 快照追加 Sender、Receiver、
  channel 原语与三个成员符号。
- conformance：`worker_pipeline` 阻塞点由 `FE:L0080` 后移到 `BE:UnsupportedNode`（线程/channel lowering 未接通）。
- 独立复审（新上下文）未发现本改动引入的缺陷；据其建议补充借用接收者用例，并登记上述两处既有缺口。
