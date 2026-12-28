# SPEC-1471：K04 选择分支的静态清理归属

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1471` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `08e41d36c` |
| 前置 Spec | [SPEC-1412](../../archive/specs/1412-k04-branch-reinit.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

在原有四组 when 投影及路径验证上，补核前端正式发布的静态清理位置、根和顺序。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 验证覆盖赋值、重建、提前返回、汇合再交付。用错误清理点、根和顺序验证缺口，复用同源原生结果。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[静态清理核对](../../../scripts/loan_kernel/phase2_replay/tests/k04_cases/static_drops.rs)从同一轮声明和语法树读取具名根、
右值完成点、返回表达式、外层块和打印临时量。原路径回放未能发现交换静态清理顺序。新增对照在正常汇合、
真臂提前返回、假臂提前返回、汇合再交付四组中分别核对 8、10、10、6 行。
合流时按最早的可达来源记账，返回臂的实例不得出现在另一出口。交换顺序或改变覆盖动作的根、
位置、来源，以及把提前返回臂的构造点挪到普通出口，均能检出。

离线清单 `scripts/loan_kernel/phase2_replay/Cargo.toml` 下定向执行 `k04_branch_reinit_cleanup`、
`k02_eligibility`、`k03_consecutive_inout_contract` 共 39 项。
K02 与 K04 共用声明自身的块身份，另在 B04 的 `generic_forwarders_reach_the_same_method` 验证同签名表达式体没有块出口。
定向测试及对应 Clippy 通过。同源程序没有变化，沿用 SPEC-1457 的八条原生路径证据。
