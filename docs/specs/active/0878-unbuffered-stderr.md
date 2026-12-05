# SPEC-0878：无库缓冲的 stderr 写入与刷新

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护标准错误的写入与错误边界 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 2、4、5 |
| 前置 Spec | [SPEC-0842](0842-unbuffered-stdout.md) |
| 路线图 | [L6](../../roadmap/by-stage.md#p4-文本与-io) |
| 语言规范 | [Guide 13 无库缓冲的 stderr](../../guide/13-program-runtime-standard-library.md#无库缓冲的-stderr) |
| 启用账本 | [v0.55](../../archive/migrations/v0.55-enablement.md) |

`koven.io.stderr` 由独立的标准源 `koven/io/stderr.ko` 包装可信原语 `stdErrorWrite`，
与 stdout 对称：编译器只对实际嵌入的 stderr 源码身份准入该原语，`Ok(Unit)`、`IoError`
字段与分类在 Koven 侧构造。原生 helper 与 SPEC-0842 的 stdout helper 共用同一实现，
仅目标描述符不同（2 与 1）。

## 非目标

不改变 abort 报告、`main` 的 Err 报告与 `println`；不交付 stdin 与 SPEC-0699 的分段输入验收。

## 验收

- 单文件与项目入口：stderr 字节（含 UTF-8 与 NUL）、空写、flush、与 stdout 各自的写入顺序。
- 断管时返回 `Err`，`operation == "stderr.write"`、`path == null`、分类 Other，程序继续运行。
- 原生 helper 的短写、信号与限额场景沿 SPEC-0842 的同一实现，按描述符参数化后复跑。

### 本地回执

2026-12-06，macOS arm64，分支 `feature/spec-0878-stderr`：

- 失败先行：`native_cli io_stderr` 两项在实现前以 L0148（导入无法解析）失败；实现后单文件与项目入口均通过，
  stderr 逐字节为 `first|中\0é`，stdout 为 `before\nevaluated\nout|after\n`；断管时 `operation`、`path`、分类
  符合合同，程序继续运行并以 0 退出。
- 原生 helper：`stderr_write_preserves_prefix_status_and_thread_signal_state` 以 `KOVEN_TEST_FD=2` 复跑 stdout
  driver 的全部场景（字节、关闭描述符、非阻塞、管道与 SIGPIPE、限额）并通过；stdout 场景同步通过。
- 宿主授权：标准源身份测试新增 stderr 冒充用例，用户同键源不获原语授权；D10 审计中 stderr.ko 计数与 stdout.ko 相同。
- `native_cli -- io_` 8/8、kovenc 单元 82/82、frontend 定向 73 项、codegen `stdout|stderr` 7 项通过；
  workspace clippy `-D warnings`、fmt、Rust 尺寸门禁、check_docs 通过。

未在本机运行：Linux x86_64 原生与 sanitizer（由 CI 覆盖）；完整 codegen lib 与 frontend 全量。

已知偏离：标准源 `koven.io` 包内两个文件的同签名 `private` 顶层函数被判为 L0097 重复，stderr 源因此使用
不同的私有辅助名；Guide 对 `private` 顶层可见性的文件作用域是否应放宽未在本切片处理。
