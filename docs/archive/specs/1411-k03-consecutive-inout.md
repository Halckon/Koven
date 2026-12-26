# SPEC-1411：K03 连续独占调用的结束身份

> **性质**：实施合同 · **状态**：done · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P3-1411` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户批准六组首批并行开发，基于 `69654e12d` |
| 前置 Spec | [SPEC-1083](../../archive/specs/1083-kernel-shadow-readiness.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

连续调用同一函数时能识别两个同型根、实参错挂和提前消费。

[独占调用测试](../../../scripts/loan_kernel/phase2_replay/tests/k03_consecutive_inout_contract.rs)复用 B05 的调用图、槽位和动作观察。核对同根连续调用及两个根交换读写角色。A05 已有的混合错误对照不另写。

保留 [ADR-0050](../../adr/proposed/0050-lang-frontend-kernel-production-takeover.md) 提案状态，不改正式判定、Refine 或 LSP。

## 验收

- [x] 交换公开开始、错挂共享归还、交换或删除任一次参考结束及提前消费都必须被检出。缺少的独占结束按实参身份保留。
- [x] [PR #994 实现候选](https://github.com/Halckon/Koven/actions/runs/51903510419) `d7258d5a6` 的双宿主 CI、Code CI Evidence v2、Kernel、F5 和 F6 通过。

## 本地验证

回放入口为 `cargo test --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --locked --offline --test <目标>`。

`k03_consecutive_inout_contract` 2 项通过。公开证据包括两个独占开始和共享归还。两处显式 inout 结束仅有参考轨迹，核对 `UnpublishedEnds`，不宣称已从 E2 发布。
