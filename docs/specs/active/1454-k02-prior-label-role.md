# SPEC-1454：K02 只读对照核验历史移动标签角色

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1454` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `45004efc1` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

当内核给出首次移动位置时，K02 影子检查同一来源的首个移动标签及其唯一性。保留不涉及移动的其他诊断的现有口径。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 同坐标的形参标签、其他文件的标签、错误顺序及重复移动标签必须暴露分歧，正确的移动和附加形参标签仍能一致。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向核验

[诊断收集](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow.rs)保留原有同源区间集合，
另外在排序去重前识别同源、首位且唯一的移动标签。现有诊断没有结构化的标签角色，
按当前值、接收者和循环回边的诊断文案区分。文案变化可能引起只读分歧。
仅在内核给出移动来源时核对，不能据此证明缺失来源、所有形参标签或所有诊断顺序一致。

旧实现把同坐标的形参当成历史位置，新增反例已复现。
`cargo test --offline --locked -p lang-frontend --lib kernel_projection::shadow` 通过 15 项，
包括正确值和接收者，以及角色、来源、顺序和重复标签反例。通用首错对照保留原来的冲突来源匹配方式。
