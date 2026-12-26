# SPEC-1410：K02 直线样本与范围反例清单

> **性质**：实施合同 · **状态**：done · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P3-1410` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户批准六组首批并行开发，基于 `69654e12d` |
| 前置 Spec | [SPEC-1083](../../archive/specs/1083-kernel-shadow-readiness.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

让直线样本的遗漏、替换或退回未比较状态能在离线验证中被发现。

[清单与测试](../../../scripts/loan_kernel/phase2_replay/tests/k02_eligibility.rs)按单元路径、输入指纹、函数和对照结果核对。复用现有前端与 K02 投影。旧分支 2f7a230bd 的 CLI 辅助代码不重复移植。

保留 [ADR-0050](../../adr/proposed/0050-lang-frontend-kernel-production-takeover.md) 提案状态，不改正式判定、Refine 或 LSP。

## 验收

- [x] 覆盖整值移出、重初始化、独立局部、重复移出和两条错误。字段、借用、分支、循环、闭包即使对照一致仍在直线范围外。未发布清理与已核对清理必须区分。
- [x] [PR #994 实现候选](https://github.com/Halckon/Koven/actions/runs/51903510419) `d7258d5a6` 的双宿主 CI、Code CI Evidence v2、Kernel、F5 和 F6 通过。

## 本地验证

回放入口为 `cargo test --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --locked --offline --test <目标>`。

`k02_eligibility` 3 项通过。普通与 K02 进程对照各检查 3 份源码、12 个函数，均无分歧。7 条必测记录中 4 条核对清理、2 条合计 3 个拒绝、1 条只核对接受。5 条反例独立登记。未覆盖全仓，也未证明标签和顺序完全等价。
