# SPEC-1451：K02 同签名调用的声明与实参归属

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1451` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `45004efc1` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

从同轮已选调用和独立的逐点预期核对同签名声明，保留原清单对 take 的约束。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 核对交错调用的接受和拒绝结果，覆盖错声明、位置、实参或投影篡改。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向核验

[交错调用](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/call_targets.rs)复用同轮 B04 推演。
四处调用依次选定两个同签名声明，正确与拒绝样本均检查调用和实参 ID、根符号、形参与诊断标签。
旧入口只认 `take`，显式清单按原文顺序逐条核销。中立槽只携带签名，声明身份由同轮来源核对。

旧核验无法处理无 `take` 的样本。首次复核再发现同一声明的第一次实参能冒用第三次实参，
加入负控后已复现并修正。离线 `k02_eligibility` 中 `call_targets` 三项通过。
