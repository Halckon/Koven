# SPEC-0842：无库缓冲的 stdout 写入与刷新

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护标准输出的错误和短写边界 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、4、5 |
| 前置 Spec | [SPEC-0831](0831-path-join.md) |
| 路线图 | [L6](../../roadmap/by-stage.md#p4-文本与-io) |
| 语言规范 | [Guide 13 无库缓冲的 stdout](../../guide/13-program-runtime-standard-library.md#无库缓冲的-stdout) |

由 `koven.io` 的标准源码包装可信写入原语，针对同一 String 借用交付 UTF-8 字节和
稳定状态。`Ok(Unit)`、`IoError` 字段与错误分类在 Koven 侧构造。编译器依据实际
嵌入标准源码身份准入原语。

验收覆盖两宿主的单文件和项目入口、UTF-8 与 NUL、和 `println` 的输出顺序、
空写和 flush、破管后继续运行并返回 `Err`、错误字段及宿主句柄保留。原生 helper
另验证短写及大小限制。正式候选仍需 PR CI 证据。

## 宿主实现边界

原生 helper 按进度重复写入，非空写入在当前线程保护 SIGPIPE 和 SIGXFSZ。
原先待处理的信号保留，写入返回前恢复原 signal mask。实现针对当前 macOS arm64 与
Linux x86_64 的现有单线程原生程序。两宿主在 T1 下的并发信号交付、进程级和线程级待处理信号的竞争随 T1 验证。

`lang-codegen` 直接引用已锁定的 `libc 0.2.191` 取得 errno、signal 常量与
`sigset_t` 的宿主布局。它已由 Inkwell 和 llvm-sys 使用，Cargo 锁定版本、源和摘要
保持原样。缓存 manifest 记录 MSRV 1.65、MIT 或 Apache-2.0，与本 workspace 的工具链
及许可证兼容。helper 使用现有系统 libc 符号，沿原生目标文件和链接路径交付。

## 本地双宿主回执

macOS arm64 与固定 Linux x86_64 各通过两项原生 CLI 回归，每项包含单文件与项目入口。
输出字节、与 `println` 的顺序、输入求值一次、空写与 flush 均核对。
生成的可执行文件使用真实断管验证 Err 字段和正常退出。两宿主各另通过一项对
LLVM 原生目标文件的八场景验证，覆盖关闭描述符、非阻塞满管道、写入限额及信号状态。
macOS 另通过 16 项标准源码身份测试；Guide 与离线账本的 24 项 conformance 测试通过。
正式候选 CI 与 sanitizer 待验。
