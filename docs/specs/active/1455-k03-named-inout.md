# SPEC-1455：K03 连续独占调用与倒序具名实参

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1455` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `45004efc1` |
| 前置 Spec | [SPEC-1411](../../archive/specs/1411-k03-consecutive-inout.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

复用连续调用的两个根，第二次调用交换书写顺序，核对真实求值、形式参数与更新对象。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 核对同根和交换根的调用轨迹、公开动作和原生结果，记录显式独占结束的发布边界。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向核验

[同源输入](../../../scripts/loan_kernel/phase2_replay/tests/k03_cases/input.rs)的第二次调用先写共享参数，
后写独占参数。原位置绑定会把读取方当作消费根，已由新增用例复现。
[离线核对](../../../scripts/loan_kernel/phase2_replay/tests/k03_consecutive_inout_contract.rs)
按实参 0、1 对应形参 1、0，核对共享先于独占和逆序归还。两次共享归还均对应原调用，
两处独占结束仍只有参考轨迹。离线 `k03_consecutive_inout_contract` 三项和定向 Clippy 通过。

[原生核对](../../../crates/lang-cli/tests/ownership_shadow_cli/k03.rs)仅运行新增的
`k03::reversed_named_arguments_consume_the_second_updated_packet`，同根与交换根分别消费 122 和 32。
输出只验证两次读写和最终交付。
