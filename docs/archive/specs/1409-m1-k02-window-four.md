# SPEC-1409：M1 第四窗口与 K02 收益复核

> **性质**：实施合同 · **状态**：done · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P3-1409` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户批准六组首批并行开发，基于 `69654e12d` |
| 前置 Spec | [SPEC-1083](../../archive/specs/1083-kernel-shadow-readiness.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

复核新主干上的维护收益，判断直线诊断是否有独立切换依据。

复用[归因工具](../../../scripts/v2_m1_k01_audit.py)，按修复主题和生产层触点检查 19 个命中项。把后端和清理的收益与 K02 分开。只更新[评审材料](../../proposals/v2-k01-m1-readiness-review.md)。

保留 [ADR-0050](../../adr/proposed/0050-lang-frontend-kernel-production-takeover.md) 提案状态，不改正式判定、Refine 或 LSP。

## 验收

- [x] 区间不与窗口 3 重叠。分别列出全部和去除纯影子的统计，说明未筛中的改动及重评条件。
- [x] [PR #994 实现候选](https://github.com/Halckon/Koven/actions/runs/51903510419) `d7258d5a6` 的双宿主 CI、Code CI Evidence v2、Kernel、F5 和 F6 通过。

## 本地验证

`python3 -B scripts/v2_m1_k01_audit.py --range 18935c3de..69654e12d --markdown` 及 `--json` 对账。272 个非合并提交，19/43 和 19/42，HOLD_SHADOW_ONLY。`scripts.tests.test_v2_m1_k01_audit` 4 项通过。未以修改行数推算工时。
