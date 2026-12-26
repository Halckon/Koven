# SPEC-1421：K02 拒绝单元的清理义务与发布边界

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：核对本项范围和验收时 · **唯一真源**：本项交付与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1421` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.100](../../guide/README.md)，无语言语义变化 |
| 批准依据 | 2026-12-26 用户确认在 #994 合并后推进 K02 缺失证据、P05 与 Registry，基点 `fd1f24972` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

在原始 rejected.ko 的完整输入中独立核对 take 的清理义务，逐项区分原单元正式发布、离线验证和生产准入。保留三次 L0131、七条必测记录及五类排除。不修改 E2/E3/E5 或生产判定。

## 验收

- [ ] 原始声明、形参、释放位置或次数不符须失败。拒绝单元保持无可执行清理产物，隔离编译不能作为原单元事实。
- [ ] 合并候选的适用 CI 和独立门禁核对。
