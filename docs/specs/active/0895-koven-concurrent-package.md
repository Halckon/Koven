# SPEC-0895：受限线程 API 归入 koven.concurrent

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护受限线程 API 的名称来源 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、5 |
| 语言规范 | [Guide 02 标准环境](../../guide/02-names-files-packages.md)、[Guide 07 跨线程 effect](../../guide/07-calls-lambdas-closures.md)、[Guide 13 线程](../../guide/13-program-runtime-standard-library.md) |
| 启用账本 | [v0.65](../../archive/migrations/v0.65-enablement.md) |
| 前置 Spec | [SPEC-0889](0889-thread-result-type.md) |
| 路线图 | T1 |

用户于 2026-12-07 裁定：受限线程 API 放在标准 package `koven.concurrent`，需显式 import（对齐 Kotlin
`kotlin.concurrent.thread`），不进入内建环境。

## 范围

- Guide 02 标准 package 表增加 `koven.concurrent`，资产路径由 T1 实施 Spec 冻结；
- Guide 13 线程小节示例加 import，并写明名称来源与“`join`/`send`/`clone`/`receive` 是类型成员”；
- Guide 07 跨线程 effect 只授予受信任标准源中的 `thread(task)` 与 `Sender.send(value)`。

## 非目标

不实现线程、channel 或其 runtime；不新增标准源资产。T1 仍为 todo：端到端依赖 E3 接通 owned move 闭包传参
（当前 `run(move { n + 1 })` 在原生降级处报 `UnsupportedNode`）与线程 runtime。

## 验收

check_docs、conformance 脚本测试通过；无代码变化。
