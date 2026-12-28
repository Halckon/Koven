# SPEC-1479：K02 接管评审的收益与独立回放联合核对

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1479` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `0cba96121` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

让评审人一次取得同题收益、原清单分母和缺证函数，明确区分离线测试成功与接管条件达成。仅供手工评审，不触发 CI 或修改生产开关。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 复用窗口 6 账本和单项离线回放，缺失或矛盾凭据必须失败，已知缺口必须明确暂停，证据齐备时仍只允许进入人工评审。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[联合预检](../../proposals/v2-k02-unit-review.md#一次核对收益与回放)复用原历史窗口审计与
[整单元回放](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/equivalence.rs)。
同一项测试原先成功但没有可读回执，现在在原清单与替换反例全部验证后，输出一条由真实凭据汇总的记录。
单独执行该项通过，其余 34 项未重复运行。离线目标 Clippy 与两文件格式检查通过。

历史窗口 `ce6924add..6669b4dde` 的初筛为 2/2，同题配对为 0/2。
在 `0cba96121` 基础上应用本项变化，当前回放七条必测，清理四条、拒绝两条，
`k02_cases/rejected.ko#take` 缺正式清理表，五条排除单列。
实际运行 JSON 和 Markdown 两种联合预检均返回 `HOLD`，退出 1。
`NO_MATCHED_REPAIRS` 与 `MISSING_UNIT_DROPS` 同时保留。
人工复核分支只用合成输入验证，不能作为净收益或生产资格证据。

`python3 -B -m unittest scripts.tests.test_v2_k02_preflight scripts.tests.test_v2_k02_costs scripts.tests.test_v2_m1_k01_audit`
15 项通过。独立复审发现格式正确的非清单缺证项也可能被误收。补充排除行、已拒绝行和伪造函数回归，
统一拒绝与固定清单矛盾的缺证记录。Git 历史不可读、回放缺失及回放失败均不得输出有效结论。
复核确认默认审计与窗口 6 原有 JSON、Markdown 输出兼容。
