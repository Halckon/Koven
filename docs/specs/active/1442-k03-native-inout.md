# SPEC-1442：K03 连续独占调用原生对照

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1442` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `6669b4dde` |
| 前置 Spec | [SPEC-1411](../../archive/specs/1411-k03-consecutive-inout.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

复用同一输入核对连续独占调用的实际读写与消费。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 同根与交换根均核对两次实参、更新与最终消费，保留两次未公开的结束记录。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[同源输入](../../../scripts/loan_kernel/phase2_replay/tests/k03_cases/input.rs)中每次写入为写入方旧值乘十再加读取方值。
[离线轨迹](../../../scripts/loan_kernel/phase2_replay/tests/k03_consecutive_inout_contract.rs)核对同型根、实参及事件顺序。
[原生运行](../../../crates/lang-cli/tests/ownership_shadow_cli/k03.rs)检查读、写与最终消费。
先把消费目标改成读取方，两项离线核验均发现符号错误，原生结果也与预期不符。
恢复后 `k03_consecutive_inout_contract` 两项和 `ownership_shadow_cli k03::` 一项通过，
原生同根为 122，交换为 32。显式独占结束仍为 UnpublishedEnds，不能由输出反推已公开。
