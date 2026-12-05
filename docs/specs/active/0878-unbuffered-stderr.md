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

待填。
