# SPEC-1452：K02 整根转移与实例归属

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1452` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `45004efc1` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

把直线词法资源的离线核验延伸到已有槽之间的移动及新绑定。分开追踪构造实例与当前绑定。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 涵盖覆盖旧值、空槽重建、自赋值和经临时变量交换，核对实际投影、清理与原生析构顺序。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向核验

[同源样例](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/sequence.rs)涵盖占用和空目标、
自赋值、新绑定、交换、往返和重建。自赋值更新正式绑定位置，保留实例构造点，无额外析构。
[回放](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/matrix.rs)复用原有的交付、清理及轨迹核对。
对 `a = b` 和新绑定，原检查分别报 `different replacement` 和 `expected direct construction`。

补齐两种投影后，离线逐单元及[单次原生运行](../../../crates/lang-cli/tests/ownership_shadow_cli/k02_matrix.rs)
均匹配七组手写顺序，共 15 个构造实例。替换来源槽和篡改目标位置均被识别。
