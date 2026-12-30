# SPEC-1337：并发 `println` 与多线程 abort 的输出

> **性质**：交付合同与验收账本 · **状态**：in-progress · **读取时机**：实现或核对本项规则时 · **唯一真源**：本片范围与实测结果

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-GUIDE-1337` |
| 所属 Phase | Phase 4–5 |
| 语言规范 | 现行 [Guide v0.104](../../guide/README.md)，[Guide 09](../../guide/09-nullability-errors.md) |
| 批准依据 | 2026-12-25 用户裁定：`println` 合成一次写出；多线程 abort 都要输出；2026-12-28 用户同意启用为 Guide v0.104 |
| 前置 Spec | [SPEC-1335](1335-e5-third-layered-review.md) |
| 前置 ADR | 无 |
| 关联 ADR | 无 |
| 阻塞项 | 无 |
| 影响范围 | lang-codegen 的 stdout 与 abort runtime |
| 语言语义变更 | 是，用户已批准；启用为 Guide v0.104，单线程输出不变 |

## 1. Goal

多线程程序的 `println` 不再由运行时分成两次写出；几个线程同时 abort 时，每份报告都完整写出且互不交错。

## 2. 修前事实

`println` 分两次写正文与换行，并发时出现两段正文相连、换行堆在后面的输出。abort 报告分多次写，先写完的线程直接终止进程，
其他线程的报告会交错或只剩半截。

## 3. 非目标

- 不保证线程之间的输出先后，也不引入用户可见的锁或缓冲。
- 不加进程内输出锁：写出期间的连续性由宿主系统决定，读端缓慢的管道或终端、较长的行仍可能被夹入其他线程的输出。
- 不等待尚未触发 abort 的线程；不改变退出信号、退出码与单线程输出字节。
- `stdout.write`、`stderr.write` 维持现状。

## 4. 边界

- `println` 用一次系统写调用提交正文与 LF；短写与 EINTR 沿用既有循环，写失败仍按既有规则 abort。
- 单个 abort 报告整体写出。进程终止前已经开始报告的线程都要写完，最后完成者终止进程；其余线程不返回用户代码。
- `exitProcess` 维持现状：立即退出，不等待在途报告。是否改为等待，待用户裁定。
- 写 stderr 失败仍忽略，不得因此死锁；报告路径不分配内存。

## 5. 验收标准

- [x] 多线程各打印多行短行、读端及时取走时，每一行完整；修前同一用例失败
- [x] 多个线程同时 abort 时，每份报告恰好出现一次且完整，进程以原信号终止；修前同一用例失败
- [x] stdout 失败、stderr 关闭、空串、含 U+0000 与大正文的输出不变
- [ ] macOS 与 Linux 均由定向测试覆盖（macOS 已在合流分支实测通过；Linux 待 PR CI 覆盖）


## 6. 验证记录

| 验收项 / 命令 | 结果 | 未运行原因 |
|---|---|---|
| 合流后 `cargo test -p lang-codegen --lib -- println`（含与 SPEC-1424 对齐后的 `threaded_println_requires_the_full_body_and_line_feed_in_one_write`） | 全部通过，0 失败 | Linux 由 PR 的 CI 覆盖 |
| `cargo clippy -p lang-codegen --all-targets -- -D warnings` | 0 警告通过 | 全量与 Linux 并发回归由 PR 的 CI 覆盖 |
