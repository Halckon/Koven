# SPEC-0918：受限线程 lowering（thread、join 与隐式 join）

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `Thread<T>` 的 SSA 类型、`ThreadSpawn`/`ThreadJoin` 操作、线程入口生成或 POSIX 线程策略 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4–5 |
| 语言规范 | [Guide 13 受限线程](../../guide/13-program-runtime-standard-library.md#线程channel-与-move-closure) |
| 架构决策 | [ADR-0045](../../adr/accepted/0045-thread-entry-contract.md) 实施切片 2 |
| 路线图 | T1 |
| 前置 Spec | [SPEC-0915](0915-thread-frontend.md) |

## 目标

`kovenc build`/`run` 编译并执行：

```koven
import koven.concurrent.*

fun main() {
    val base = 40
    val worker = thread(move { base + 2 })
    println(worker.join())
    val implicit = thread(move { println("worker") })
}   // implicit 在此隐式 join
```

## 设计

- **调用点特化**（ADR-0045 第 1 层）：前端只给授权源 `thread` 声明的第 0 形参标记跨线程 effect，
  调用描述符的 `crosses_thread()` 因此唯一识别该调用点（`ssa/thread_spawn.rs`），不新增前端事实。
  unit 规划跳过 `thread` 函数体的实例化；refine 对 lambda 字面量实参形成具体闭包 `C` 并生成 `ThreadSpawn`
  （`refine/build/thread.rs`，准入 `refine/subset/thread.rs`）。函数类型值或命名闭包变量报 UnsupportedNode；
  兼容路径（`unit_lower`）对线程调用一律报 UnsupportedNode。
- **SSA 类型** `Thread { result: T }`：MoveOnly，物理布局 `{ 平台句柄, 启动包指针 }`，与 `C` 无关。
- **启动包** `{ T 结果槽, C 环境 }`：结果槽在前，`join` 与 drop 只需 `T` 即可定位结果；堆分配。
- **`ThreadSpawn { closure }`**：按值消费闭包，分配并填充启动包，以每个调用点各一份的单态入口
  `koven.thread.entry.N(packet)` 调用平台 spawn；入口从包中取出环境、调用 thunk、把结果写入结果槽。
  创建失败按 Abort 合同终止。
- **`ThreadJoin { thread }`**：按值消费句柄，等待线程结束，取出结果，释放启动包。
- **隐式 join**：`Thread` 的 drop glue 等待线程结束，析构结果并释放启动包；作用域末尾析构沿前端资源 drop 事实
  （SPEC-0915 已把 `Thread<T>` 归为资源）。
- **平台策略**（第 3 层）：v1 唯一实现为 POSIX `pthread_create`/`pthread_join`（attr 为默认，`pthread_t` 按
  size_t 宽度传递），位于 `llvm/runtime/thread.rs`。macOS 的 libSystem 与 Linux glibc ≥ 2.34 的 libc 都提供
  这两个符号，不新增链接参数。join 失败同样按 Abort 合同终止。
- **verifier**：`ThreadSpawn` 要求无参、会正常返回、只含 owned 捕获的闭包（共享捕获借用调用方栈帧，跨线程会
  悬垂），结果为对应 `Thread`；`ThreadJoin` 交付句柄声明的结果（Unit 时无结果）。二者在所有权上按值消费操作数。
  drop glue 内核门新增 `DropGlueTypeKind::Thread`（`FreeAndRecurse`），Kani 枚举同步。

## 非目标

channel 后端（切片 3）；把函数类型值或命名闭包变量交给 `thread`；`Thread<T>` 作为字段、形参或返回值的
专门验收（类型本身不禁止）；线程栈大小配置（使用平台默认，macOS 次线程默认栈较小）。

## 已知限制

- 只接受 lambda 字面量作为 `thread` 实参；`move { error(..) }` 等 `Nothing` 结果在前端推导失败（L0140）。
- 使用平台默认线程栈（macOS 次线程默认 512 KiB），深递归的 worker 可能先于主线程栈溢出。
- `Thread<T>` 作为 class 字段或容器元素没有专门验收（作为返回值与 owned 形参已验收）。
- `verify_ownership/operation.rs` 登记有界尺寸例外 999→1002（scripts/rust-size-policy.json）。

## 验收

- `native_cli thread_native` 5 项，前 3 项单文件与项目入口一致：join 交付 Int、String、class 与 Unit 结果；move 闭包
  捕获 String 与 List；多线程并存；作用域末尾隐式 join；提前 return 前 join；worker 内 `error` 使进程以 134
  终止，报告指向 worker 中的源码位置。输出与调度无关（见测试注释）。
- `Thread<T>` 作为返回值与 owned 形参跨函数传递，返回 `Thread<Unit>` 后由调用方隐式 join。
- 循环中 spawn/join 两万次在 256 KiB 主线程栈下不溢出（句柄槽位于入口块）。
- 独立复审（新上下文）发现两处问题，均先以失败用例复现再修复：句柄槽 `alloca` 位于循环内导致栈随迭代
  增长（70 万次 SIGSEGV），改用入口块分配；`Thread` 未登记为 first-class 值，跨函数传递时 SSA verifier
  失败并报 InvalidModel，已登记。复审另确认结果析构、无捕获闭包、Unit 结果、class 字段与 `MutableList`
  元素、临时值 join 均正确，libgmalloc 与 `leaks` 下无错误。
- `lang-codegen thread_operation_tests` 3 项：owned 捕获闭包的 spawn/join 通过 verifier；共享捕获与错误的 join
  结果类型被 `OperationContract` 拒绝。
- `lang-codegen-kernel`：drop glue 分类单测与 Kani 枚举覆盖 `Thread`。
- macOS `leaks --atExit`：三个线程程序 0 泄漏。
- SPEC-0915 的“构建返回结构化失败”测试由本片取代并删除。
