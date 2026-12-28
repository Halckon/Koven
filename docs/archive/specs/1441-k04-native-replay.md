# SPEC-1441：K04 分支替换与原生析构顺序

> **性质**：实施合同 · **状态**：done · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P3-1441` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `6669b4dde` |
| 前置 Spec | [SPEC-1412](../../archive/specs/1412-k04-branch-reinit.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

复用 K04 原始分支样本和变换，在可构建的路径上核对实际的交付、覆盖与析构顺序。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 两臂、两种提前返回、汇合后移出共四组八条路径与预期实例次序一致，未重建单列。
- [x] [#1000 验收](https://github.com/Halckon/Koven/actions/runs/52119172824) `36b8207cb` 的两端定向测试、Clippy、Linux Preview、F5 与 Kernel 通过。macOS Preview 未取得执行机，消费跳过，汇总未通过。用户明确豁免该项后合入 `45004efc1`，不作双宿主发行证据。

## 定向验证

[离线回放](../../../scripts/loan_kernel/phase2_replay/tests/k04_branch_reinit_cleanup.rs)与
[原生核验](../../../crates/lang-cli/tests/ownership_shadow_cli/k04.rs)从同一份[完整程序](../../../scripts/loan_kernel/phase2_replay/tests/k04_cases/branch.ko)
生成四个可构建变体。交换同型实例的标记时输出比较能发现异常。
`k04_branch_reinit_cleanup` 三项及 `ownership_shadow_cli k04::` 一项通过，分别核对交付、覆盖和析构顺序。

另将原始程序中的 `current = Resource("reinitialized")` 替换为空串，保存为新文件并执行
`kovenc run`。退出 2，stdout 为空，提示 `ownership analysis contains deferred codegen facts`。
该变体仅验证离线条件清理，未验证原生运行，不将当前受限状态固定为原生验收预期。
