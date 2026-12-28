# SPEC-1457：K04 when 路径的投影与原生析构

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1457` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用 #1002 的 `0fa7db1ce` |
| 前置 Spec | [SPEC-1412](../../archive/specs/1412-k04-branch-reinit.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

复用 K04 双臂样例，以实际 when 投影核对转移、重建、提前返回与汇合清理。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 以路径和构造点核对两臂的清理次序，包含错误实例负控与同源原生结果。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[四组同源变换](../../../scripts/loan_kernel/phase2_replay/tests/k04_cases/input.rs)将布尔 if 改成
`when (flag)` 的 true 和 else 两臂。沿用 B06 的块编号会误认实际投影中的分支。
[独立回放](../../../scripts/loan_kernel/phase2_replay/tests/k04_cases/when.rs)改从实际边和源码位置识别两臂，
检查交付点及选择的实例。交换真假边后返回路径集合仍不变，源码核验能发现错误。
替换为未选臂的实例或颠倒清理次序均被拒绝。
复核时保持整个调用区间不变，只将实参错误定位到函数名。补核整根及实参区间后检出该变异。未扩展 B04 的支持范围。

离线 `k04_branch_reinit_cleanup` 四项和 Clippy 通过。
[原生验证](../../../crates/lang-cli/tests/ownership_shadow_cli/k04.rs)仅运行新增
`k04::when_replacements_follow_the_selected_arm_and_exit`。正常汇合、两种提前返回及汇合交付各验两臂，
八条路径的输出与析构次序均匹配。
