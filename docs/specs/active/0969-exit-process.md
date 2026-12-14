# SPEC-0969：koven.system.exitProcess

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `koven.system`、进程退出原语或 `kovenc test` 的 exited 判定时 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2（标准源授权）；4/5（进程退出原语）；CLI（测试监督） |
| 语言规范 | [Guide 13 进程退出](../../guide/13-program-runtime-standard-library.md#进程退出-kovensystemexitprocess) 与[测试进程与报告](../../guide/13-program-runtime-standard-library.md#测试进程与报告)（v0.86，[启用账本](../../archive/migrations/v0.86-enablement.md)） |
| 路线图 | L6（D9） |
| 前置 | 无 |

## 用户决定（2026-12-14）

D1 是（`koven.system`，显式 import）；D2 改写后是（不跑析构、不 join、不额外刷新，不等于 OS 不回收句柄）；D3 a（任意 Int，
只承诺 Linux/macOS 观察低 8 位）；D4 否（测试中 `exitProcess(0)` 不记 passed，非零退出不冒充 returned-error，记 `exited`）。
进程退出场景放子进程测试。

## 验收（先写失败测试）

| 项 | 证据 | 结果 |
|---|---|---|
| 未 import 时 `exitProcess` 不可见；用户源码不能直接调用底层原语（L0164） | frontend / native_cli | 待验 |
| `exitProcess(3)` 使 `kovenc run` 退出码为 3；`exitProcess(256 + 7)` 观察到 7；结果类型 `Nothing` 可用于分支 | native_cli（子进程） | 待验 |
| 不运行析构：带 deinit 打印的局部在 exitProcess 后不打印；之前已写出的 stdout 保留 | native_cli | 待验 |
| 子线程中调用结束整个进程，不 join 主线程持有的其他线程 | native_cli | 待验 |
| `kovenc test` 中 `exitProcess(0)` 与 `exitProcess(1)` 均记 `exited`（失败），JSON outcome 为 `exited`、exit_code 为实际码；正常返回仍 passed | lang-cli test_cli | 待验 |
