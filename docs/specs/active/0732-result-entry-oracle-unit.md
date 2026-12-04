# SPEC-0732：校正 Result 入口探针的 Unit 值

> **性质**：验收修订 · **状态**：in-progress · **读取时机**：核对 Result 进程入口的原始语料 · **唯一真源**：本片单探针的输入与输出证据

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 6 |
| 基点 | `9ffb63d766cabfa755d38098b565d8d33eedc2f5` |
| 路线图 | [L21](../../roadmap/by-stage.md#p4-文本与-io)、[V2](../../roadmap/by-stage.md#p5-验收与发布) |
| 前置 Spec | [SPEC-0591](0591-result-process-entry.md) |

[原探针](../../../conformance/probes/z10_main_result_ok.ko) 的 `Ok(Unit)` 把类型名用于值位置，
在两个入口均报 L0080。经 Guide 13 已定义返回 Unit 的 `println` 构造 Ok，保留一次输出、
预期字节和退出 0。原单文件 SHA-256 为 `745b9350135ea91711f076314ea07bc86ec0d5f3e41debcae7e99f33fdc15a6e`，
修订单文件 SHA-256 为 `bd92865a77785704589f53aa24a5d3503c87f7b8dbec3bdeb13c65a245b8a1b0`。

以实际 0590、0591 与 0731 的组合 macOS CLI 执行八条命令。原文件两个 check 拒绝，修订文件
两个入口的 check、build、run 均通过，两次运行 stdout 精确为 `main-result\n`，stderr 为空。
回执 SHA-256 为 `15eb6c869afec51c5babee4637c3f5d08d72c9ccbeb3f0b91e0c5df7bec5b04d`。本片晋升 z10，正式候选双宿主 CI 待验。

## 文本日志程序的同类 Unit 修订

保留原输入及 179 字节输出目标。将独立调用与 `return Ok(Unit)` 合成
`return Ok(checkInvalidUtf8())`，该函数在同一位置仍执行一次。原始输入的
SHA-256 为 `347410e489afcfb109f5015de495108c5cfe15b8dc7f15c8bfbf3a0007bc6e4b`，
修订输入为 `875aacbb16e75339af9e72e885aca9b2f45507e632dba01ee94301c8f5bc7ef6`。

固定 macOS 和 Linux 的同编译器对照各执行原始及修订输入的单文件和项目
`check`、`build` 与 `run`。原输入四布局均在 `Unit` 报 L0080，修订输入四布局
均通过 `check`，原生阶段拒绝 MoveOnly 枚举的 Result 入口形状。保持程序未实现登记。
