# SPEC-1472：K02 单块清理的槽位与符号完整性

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1472` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `04ab232e7` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

单块清理对照不得因同一处映射缺失而同时丢掉双方证据。保留无符号代理槽与匿名闭包的原有边界。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 注入漏项、重复项和越界映射，要求报告内部对照故障，并核对正常样本和拒绝单元的行为。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[故障注入](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02/immediate_tests.rs)复现两项误报。
移除槽位映射后两次释放均被略去，仍报告零次一致。重复登记同一映射也会通过。
现要求单块清理中自有槽都有对应符号，双向查找唯一且槽位有效。已移空的自有槽同样需要映射。
同时验证重复符号、重复槽和越界槽。上述错误只产生影子内部故障。

匿名共享代理本身无清理义务。沿用 `checked_flow_flags` 生成该样本的清理计划，保留真实释放，
再插入分别指向无符号代理和越界槽的多余动作，两者都能被发现。撤回变异后仍核对一次释放。
本项验证映射结构，不凭这张表推断两个有效符号是否与原声明一一对应。声明身份另由离线回放核对。
多块和闭包树不在本项变更范围。

运行 `cargo test --offline --locked -p lang-frontend --lib ownership_checking::kernel_projection::shadow::k02`
及 `--test ownership_k02_shadow_contract`，初次 10 和 15 项通过。复审后补独立的同符号不同槽与代理样本，
复跑受影响模块五项通过。新增代理计划负例后，修正测试中不适用于借用根的计划构造器，单独复跑该项通过。
前端库和合同目标的 Clippy 通过。未重复执行全仓扫描。
