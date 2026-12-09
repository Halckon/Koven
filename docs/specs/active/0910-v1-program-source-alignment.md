# SPEC-0910：V1 验收程序源对齐现行 Guide

> **性质**：交付合同和验收账本 · **状态**：in-progress · **读取时机**：维护 V1 验收语料 · **唯一真源**：本实施切片

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 所属 Phase | 4 |
| 语言规范 | [Guide 09 可空性](../../guide/09-nullability-errors.md)、[Guide 13 受限并发](../../guide/13-program-runtime-standard-library.md) |
| 路线图 | V1、T1 |
| 前置 Spec | [SPEC-0909](0909-propagation-pending-call-loans-and-views.md) |

两份冻结验收程序在后续 Guide 版本下自身不合法。用户裁定（2026-12-09）修正源码而非保留为不合法样例：

- `linked_stack`：`while (rest != null)` 守卫内对已窄化值写 `rest!!`，Guide 09 报 L0085。改为 `val node = rest`，
  `expected.txt` 不变。测试层原先用替换得到的合法变体（`v1_refine_sources::stack_source`）改为直接使用冻结源。
- `worker_pipeline`：Guide v0.65（SPEC-0895）起线程 API 由 `koven.concurrent` 显式 import 提供，源码补
  `import koven.concurrent.*`（与 Guide 13 示例一致）。`koven.concurrent` 标准源尚未提供，程序仍由 T1 阻塞，
  标记由 `FE:L0080` 变为包未加载诊断；T1 实施另开 Spec。

## 非目标

不改 Guide、不改 `expected.txt`、不实现 `koven.concurrent`。

## 验收

- `linked_stack` 两入口输出与 `expected.txt` 逐字节一致，晋升 `run_ok`（programs 9/10）。
- `worker_pipeline` 仍为预期失败，标记更新；conformance 自检快照计数同步。
- `project_cli v1_refine_acceptance` 与 codegen `compatibility_census::v1_delivery` 使用冻结源通过。
