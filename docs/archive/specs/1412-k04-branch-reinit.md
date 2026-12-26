# SPEC-1412：K04 分支重初始化与逐路径清理

> **性质**：实施合同 · **状态**：done · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P3-1412` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户批准六组首批并行开发，基于 `69654e12d` |
| 前置 Spec | [SPEC-1083](../../archive/specs/1083-kernel-shadow-readiness.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

核对两臂覆盖旧值、交付再赋值、汇合与提前返回的逐实例责任。

[分支回放](../../../scripts/loan_kernel/phase2_replay/tests/k04_branch_reinit_cleanup.rs)沿用 B06 源码投影、清理模型和出口校验。该投影使用布尔 if 和 Unit，保留既有 when 测试，不扩张生产投影。

保留 [ADR-0050](../../adr/proposed/0050-lang-frontend-kernel-production-takeover.md) 提案状态，不改正式判定、Refine 或 LSP。

## 验收

- [x] 每条路径分别检查初始值、同型兄弟和替换值。遗漏、重复、逆序、同槽新旧互换及跨臂交换均须被检出。
- [x] [PR #994 实现候选](https://github.com/Halckon/Koven/actions/runs/51903510419) `d7258d5a6` 的双宿主 CI、Code CI Evidence v2、Kernel、F5 和 F6 通过。

## 本地验证

回放入口为 `cargo test --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --locked --offline --test <目标>`。

`k04_branch_reinit_cleanup` 3 项通过。5 份源码、10 条路径。4 份与静态动作匹配。未重建对照为 1 次交付、1 个条件清理和 2 个未发布析构。精确实例顺序只在离线模型验证，未做 when 逐路径或原生运行。
