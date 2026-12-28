# SPEC-1467：K02 原拒绝单元诊断复核与整体回退

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1467` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `bd24b5901` |
| 前置 Spec | [SPEC-1421](../../archive/specs/1421-k02-rejected-unit-evidence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

区分原单元诊断已对齐、缺证与对照异常。无论诊断是否已对齐，均保留原分析并明确缺失的清理证据。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 验证原输入、缺失或错误行与混入旧轮次时的分类，复用独立重放，不允许拆分补证。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[原单元独立重放](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/unit_review.rs)先复现两个错误分类。
现仅在原文、轮次和清单行一致且得到 `MissingUnitDrops`、`Rejected(1)`、`Rejected(2)` 时，
才报告诊断一致但 `take` 缺清理表。缺行、拆出后挪用清理结论、同总数不同分配的诊断均不能得到该结论。
每种拒绝都保留原分析，未发布执行事实。

运行 `cargo test --offline --locked --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test k02_eligibility`，
31 项通过，同目标 Clippy 与单文件格式检查通过。
