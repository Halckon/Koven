# SPEC-1439：K02 双入口诊断与撤回基线

> **性质**：实施合同 · **状态**：done · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P3-1439` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `6669b4dde` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

对同一批原始输入比较 CLI、LSP 在启用影子前、中、后的正式诊断。LSP 维持当前实现。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 复核真实进程、顺序与主次位置，补 Unicode 位置及破坏性对照。明确区分影子开关与生产回退。
- [x] [#1000 验收](https://github.com/Halckon/Koven/actions/runs/52119172824) `36b8207cb` 的两端定向测试、Clippy、Linux Preview、F5 与 Kernel 通过。macOS Preview 未取得执行机，消费跳过，汇总未通过。用户明确豁免该项后合入 `45004efc1`，不作双宿主发行证据。

## 定向验证

[进程核验](../../../scripts/check_ownership_k02_entries.py)直接使用本次构建的 kovenc 与 lang-lsp。
先确认只比较两端会漏掉共同错序和错标首次移出，再加入原文定位与变异测试。
运行 `python3 -B scripts/check_ownership_k02_entries.py`，三份固定输入和插入非 BMP 注释的拒绝样本
均通过关闭、开启、再次关闭三轮，共 12 对进程。每轮正式诊断分别为 0、3、0、3 条。
CLI 影子报告与正式诊断分开读取。LSP 只作原路径对照，未启用新判定器。
[反例](../../../scripts/tests/test_check_ownership_k02_entries.py)覆盖两端共同错序、错标来源、
错误的 UTF-16 列、次位置结尾和诊断丢失。集成脚本从同一 Cargo 目标目录读取两个入口。

独立复核后补验重复 JSON 键、布尔值冒充整数和浮点列号，入口及影子解析测试共 10 项通过。
`test_recovery_gates.CompositionContracts` 三项验证两个工具来自同一目标目录，失败后停止后续步骤。
