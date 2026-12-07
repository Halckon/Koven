# SPEC-0889：thread 结果类型统一为 T

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 `thread`/`Thread<T>` 规范 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 5 |
| 语言规范 | [Guide 07 参数模式表](../../guide/07-calls-lambdas-closures.md)、[Guide 13 线程](../../guide/13-program-runtime-standard-library.md) |
| 启用账本 | [v0.64](../../archive/migrations/v0.64-enablement.md) |
| 路线图 | T1 |

用户于 2026-12-06 裁定：Guide 07 写 `move () -> Unit`、Guide 13 写 `fun <T> thread(own body: move () -> T): Thread<T>`
的冲突统一为 `T`（Kotlin 生态的 `Future<T>`/`Thread` + 结果交付的通用做法）。

## 范围

只改 Guide 07 表格一行与其后“thread 返回类型留白”的措辞；参数模式不变。不实现线程（T1 仍为 todo，依赖 N04）。

## 验收

check_docs、conformance 脚本测试通过；编译器无 `thread` 绑定，无代码变化。
