# SPEC-1438：K02 拒绝单元整体回退离线验证

> **性质**：实施合同 · **状态**：done · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P3-1438` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `6669b4dde` |
| 前置 Spec | [SPEC-1421](../../archive/specs/1421-k02-rejected-unit-evidence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

在原单元范围验证拒绝和缺证必须整体沿用旧结果。保留七条必测和五条反例，不给拒绝单元补发清理。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 核对正式多错顺序、验证失败、保留与未发布的事实，覆盖缺证、异常、混合范围和错误注入。
- [x] [#1000 验收](https://github.com/Halckon/Koven/actions/runs/52119172824) `36b8207cb` 的两端定向测试、Clippy、Linux Preview、F5 与 Kernel 通过。macOS Preview 未取得执行机，消费跳过，汇总未通过。用户明确豁免该项后合入 `45004efc1`，不作双宿主发行证据。

## 定向验证

[整单元评审](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/unit_review.rs)先用仅检查分歧的实现
复现误收拒绝单元与缺行的接受单元。修正后，只有完整的固定接受样本给出四条独立证据。
混合、跨轮、缺行、换序、判定与清理差异、内核 Invalid 与 Unsupported 均保留旧产物。
原拒绝单元保留三条有序 L0131、一个绑定及六条实参合同，验证失败，交付与清理为空。
仍缺 take 的正式 UnitDrops，原七条必测及五条反例未改。

在 `scripts/loan_kernel/phase2_replay` 运行 `cargo test --locked --test k02_eligibility`，
18 项通过，其中新增 5 项。对应目标 Clippy 与 rustfmt 通过。本次只覆盖单文件基础 Unit。

复核发现，同一份类型检查结果产生的不同所有权分析仍可能混用。先复现误收，再让每行携带原分析身份。
复验 `k02_eligibility unit_review` 六项通过，包括整轮与末行替换，另 13 项复用前轮结果。
