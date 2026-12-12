# 所有权生命周期审计边界（已退役）

> **性质**：退役记录 · **状态**：retired（2026-12-11） · **读取时机**：查阅已删除的 D10 生命周期审计时 · **唯一真源**：SPEC-0341 账本与 git 历史 · [细化层入口](ownership-refinement.md)

默认关闭的 D10 生命周期审计（`d10-catalog-experiment` feature 下的 `ssa/d10_project_audit` 及其 catalog、split-source、实验对象 CLI）已整体删除。它从不扩大生产准入，退役不改变任何默认构建行为。

原审计的证明域、token 竞争规则与残余 gap 记录保留在
[SPEC-0341 D10 生命周期消费](../specs/active/0341-shared-lowering-core.md#d10-有界入口生命周期实际消费2026-11-15)
及退役账本条目中；需要原始实现时以 git 历史为准（删除前基线 `main@7d9a0ae1`）。
