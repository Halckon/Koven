# SPEC-1460：K02 跨文件声明变更与覆盖撤回

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1460` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已核对的 `00f0701f7` |
| 前置 Spec | [SPEC-1458](1458-k02-evidence-consumers.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

复用双入口对照和 ADR-0021 的初始 sourceSet，区分未改调用方、被调方覆盖及关闭后的形参位置。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 同一会话跟踪标签变化、版本和清空，排除陈旧回报及误读磁盘。撤回时核对 CLI 关闭影子后的正式输出。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[双入口对照](../../../scripts/check_ownership_k02_entries.py)沿用倒序具名调用的两项错误。
保持调用方 v2 不动，打开被调方原文再编辑到 v3。两处形参标签向后移动一行和八个 UTF-16 单位，
主位置和移出位置不变。关闭被调方后恢复原标签，再修复并关闭调用方。初始化之后七轮诊断数为
2/2/2/2/2/0/0。两次关闭都比较了施加和撤去影子时 CLI 的正式输出，逐字节一致。

首次复核发现临时磁盘与原件相同，错误回读磁盘也能通过。
现在先固定 CLI 及各轮坐标，再将两份文件留在不同于初始快照的状态，按
[ADR-0021](../../adr/accepted/0021-lsp-explicit-source-set-protocol.md)核对。
`python3 -B -m unittest scripts.tests.test_check_ownership_k02_entries` 12 项通过。
仅重跑有变化的具名项目会话。LSP 仍用正式检查器，本例不证明已切换生产权威。
