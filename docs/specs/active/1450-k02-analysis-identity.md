# SPEC-1450：K02 只读对照的产物来源核验

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1450` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `45004efc1` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

检验同一份源码重复解析和类型检查时，K02 是否误把不同轮的名称、类型和所有权结果拼为一份证据。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 同轮克隆仍可核对。不同类型或名称分析的错配不得报为一致，且不得新增正式诊断、重建索引或改变生产判定。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 入口核对

`unit_build.rs` 的常规检查用同一份类型检查结果产生所有权产物，随后将两者一起送入
`record_k02`。重试先清空暂存结果。常量路径与所选入口的显示补全重新检查不进入该对照。
本项针对直接使用 K02 接口时混入另一轮产物的风险，未发现正式编译流程传错分析结果。

在同一份类型检查产物上可以多次运行所有权检查。只有一份所有权输入时，不能从类型身份
推断两次所有权分析相同。离线组合多行结果另按
[逐行身份](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/unit_review.rs)核对。

[来源反例](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02/identity_tests.rs)
复用同一份索引重新解析名称、复用相同名称重新检查类型。原实现分别可能给出清理一致或缺清理的接受结论。
请求文件缺失会少一行，重复会误取首份，错挂同形解析结果可能被归为范围外。
只读入口现在按请求文件收集输入，逐个索引声明核对。异常文件不能影响其余有效文件。
校验不重新解析源码、不重建索引，也不重新审定项目依赖权限。

复审又发现两类同形错配。在相同内容的新 SourceMap 上原本会退为范围外。
保留原文件与 SourceId 但更换稳定来源键时还会误报一致。补充项目名、根、逻辑路径和内存文档替换后，
这些输入均报告 KernelFailed，未修改正式前端产物。该接口仅对请求范围内现有的顶层函数出行。

## 定向验收

前端 K02 模块 7 项（含 4 项新回归）、ownership_k02_shadow_contract 10 项、
ownership_k02_shadow_cli 2 项、定向 Clippy 与格式检查通过。重建 kovenc 后以 JSON 格式并启用 K02 复核四条路径。

| 输入 | 实测结果 |
|---|---|
| single_file_analysis/const_move.ko | 退出 1，有 L0131，未进入普通对照 |
| single_file_analysis/ownership.ko | 退出 1，两个 L0131 来自同一拒绝函数 |
| cleanup-conditional-after-join.ko | 退出 2，仍有三个函数的影子报告 |
| local-workspace/apps/report/project.toml | 退出 0，四个用户函数均在范围外 |

上述结果均未出现内核分歧。另用同一编译器验证跨文件命名实参项目，
三轮诊断数为 2、2、0，形参标签指向正确的对端声明。
