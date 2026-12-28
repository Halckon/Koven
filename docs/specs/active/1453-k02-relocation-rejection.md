# SPEC-1453：K02 整根转移后的拒绝与回退

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1453` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `45004efc1` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

核对资源移至另一槽后再次消费原槽的拒绝位置，验证重建前后首次移出位置以及整单元拒绝。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 核对正式诊断标签和内核的首次移出位置，覆盖错误来源或错误操作数的反例，拒绝时不发布清理。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向核验

[拒绝回放](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/matrix.rs)覆盖四种移动后消费原槽，
以及右值已移出、目标分别空或非空的两种赋值。六组共九条 L0131，核对原序、首次移出及适用的形参标签。
赋值右值没有选中形参，不能复用调用诊断的标签列表。原单元验证失败且没有发布清理。

独立复核发现将目标换为来源本身仍得到相同的两组诊断。负控已复现，补核两端符号对应的槽、
目标名称、右值和完整赋值区间后可识别。与 SPEC-1488、SPEC-1452 共用离线
`cargo test --locked --offline --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test k02_eligibility`，
28 项通过，定向 Clippy 通过。未扩大固定清单。
