# SPEC-0915：受限线程前端（koven.concurrent 的 thread 与 join）

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `koven.concurrent` 名称、`Thread<T>` 类型身份或 `thread`/`join` 的前端检查 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2–3 |
| 启用账本 | [v0.71](../../archive/migrations/v0.71-enablement.md) |
| 语言规范 | [Guide 13 受限线程](../../guide/13-program-runtime-standard-library.md#线程channel-与-move-closure)、[Guide 07 Transferable 与跨线程 Effect](../../guide/07-calls-lambdas-closures.md#transferable-与跨线程-effect) |
| 架构决策 | [ADR-0045](../../adr/accepted/0045-thread-entry-contract.md) 实施切片 1 的线程部分 |
| 路线图 | T1 |
| 前置 Spec | [SPEC-0914](0914-lambda-tail-inference.md)（无参 lambda 尾值推导） |

## 目标

`kovenc check` 接受并检查 Guide 13 的线程表面：

```koven
import koven.concurrent.*

fun main() {
    val worker: Thread<Int> = thread(move { 40 + 2 })
    val answer = worker.join()
}
```

## 设计（2026-12-10 用户裁定：内建类型构造器）

- **类型身份**：`Thread<T>` 是编译器拥有的内建类型构造器（与 `Box`/`Rc` 同一身份机制），一个类型实参；
  不满足 `Copyable`、`Transferable`、`Equatable`、`Hashable`、`Display`。不用受信 class + `deinit` 表示：
  `own fun join()` 消费 `this` 后仍会执行 `deinit`（等于再 join 一次），且句柄字段没有不可伪造的类型。
- **名称来源**：`Thread` 不进入全局内建查找。宿主加载并授权的标准源 `koven/concurrent/concurrent.ko`
  （`package koven.concurrent`）把它作为包成员导出；只有 exact 或 wildcard import 该包才能解析。
  用户源声明同名 package 不获得该导出（授权绑定实际 `SourceId`，不看包名或路径）；该 package 内与导出
  同名的源码顶层声明报 L0150。导出与源码声明同处一套文件绑定规则：exact 冲突报 L0150，wildcard 与其他
  package 同名声明歧义报 L0151，exact import 别名照常遮蔽内建名。
- **`thread`**：在该标准源中以普通泛型签名声明
  `fun <T : Transferable> thread(own body: move () -> T): Thread<T>`，推导复用 SPEC-0914，
  `T` 的 `Transferable` 检查复用上界检查。只有授权源中的这一声明的第 0 个形参获得编译器绑定的
  cross-thread effect（Guide 07），capture 不满足 `Transferable` 时由既有所有权检查报 L0139。
  函数体调用隐藏原语 `concurrentThreadSpawn(body)`，该原语只在授权源内可解析；
  切片 2 在调用点按具体闭包单态化（ADR-0045 第 1–2 层），不降级该函数体。
- **构造**：`Thread` 没有构造器，`Thread(...)` 报 L0143。
- **`join`**：`Thread<T>` 的内建成员 `join(): T`，消费接收者（`Value` 交付），不接受类型实参或实参。
- **析构**：`Thread<T>` 按资源类型参与词法作用域析构（隐式 join 有可观察的阻塞效果，不得提前析构）。
  2026-12-10 用户裁定，Guide v0.71 修订 Guide 10 资源类型定义与 Guide 13 隐式 join。

## 非目标

channel（`Channel`/`Sender`/`Receiver`/`channel`）的前端与 lowering（随 ADR-0045 切片 3）；线程 lowering、
运行时与 POSIX 策略（切片 2）。本片 `kovenc build`/`run` 对使用 `thread` 的程序返回结构化的后端不支持错误，
不 panic；未使用 `thread` 的程序不受影响（泛型 `thread` 只在被调用时实例化）。

## 已知限制

- move 闭包环境只读，不能把捕获移出：`thread(move { label })` 报 L0133，需 `label.clone()` 等复制；
  这是现行闭包规则，不由本片改变。
- V1 程序 `worker_pipeline` 的阻塞点由“包未加载”（L0148）前移到 channel 名称未解析（L0080），
  `scripts/conformance_catalogs.py` 同步其允许标记。

## 验收

- `native_cli thread_frontend` 8 项：wildcard/exact import 与隐式 join 写法 `check` 通过；未 import 时
  `thread`/`Thread` 都报 L0080；Rc capture 报 L0139，`Rc`/`Thread` 尾值报 L0141，join 后再 join 报 L0131；
  用户自定义同签名 `thread` 不获得跨线程检查；`build` 返回退出码 2 的结构化失败、无 panic；项目模式下
  导出与 `lib.Thread` 的 wildcard 歧义（L0151）、两种顺序的 exact 冲突与本地同名类（L0150）、伪造
  `package koven.concurrent` 的同名类（L0150）；`import koven.concurrent.Thread as Int` 遮蔽内建 `Int`；
  `Thread(1)` 报 L0143。
- 独立复审（新上下文）发现上述导出冲突被静默吞掉、`Thread(1)` 进入内部错误、未授权测试断言过弱，
  均已先补失败测试再修复；未授权测试改为断言 L0080 落在用户源的 `Thread` 上。
- `lang-frontend thread_frontend_types` 2 项：`Thread<Int>` 与持有它的 class 分类为资源；未授权时用户源的
  `Thread` 报 L0080。
- `standard_environments` 快照：`Thread`、`concurrentThreadSpawn` 有编译器绑定且不进入全局查找。
- 标准源身份、排序与 D10 项目范围计数（concurrent 源 `(1, 0, 1, 0, 1)`，实参合同 272→273）同步。
- 本地 macOS：`cargo test -p lang-frontend` 全部通过；`native_cli` 全量（`--test-threads=4`）通过；
  `lang-lsp`、`lang-cli-kernel`、`lang-std` 通过；`cargo clippy --workspace --all-targets -D warnings`、
  `cargo fmt --check`、`check_rust_sizes --base origin/main`、`check_docs`、脚本单测 64 项通过；
  `conformance_gate --cli target/debug/kovenc`：合入最新 main 后 180/182 probes、programs 9/10、regression 0。
- 未运行：Linux 与 Kani/Lean（待 CI）；`lang-codegen` 全量（本片未改 codegen 源码，新枚举变体由其既有通配分支处理）。
