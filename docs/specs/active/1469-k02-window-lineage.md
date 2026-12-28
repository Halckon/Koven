# SPEC-1469：K02 工时评审窗口的历史连续性

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1469` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `bd24b5901` |
| 前置 Spec | [SPEC-1409](../../archive/specs/1409-m1-k02-window-four.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

防止相互分叉或倒置的提交端点被当作同一段演进的前后对照，不限定合并方式。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 用真实临时 Git 历史覆盖分叉、倒置和合入后的窗口，复用已登记的有效工时账本。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[工时归因工具](../../../scripts/v2_m1_k01_audit.py)仅在提交 K02 配对工时账本时要求起点是终点的严格祖先。
临时 Git 仓库构造同源分叉、倒置、原地和合并历史。原实现误收前三种窗口，修复后均在计算工时前拒绝。
合并提交的第二父节点可以作为起点，未限制为第一父链。

`python3 -B -m unittest scripts.tests.test_v2_k02_costs scripts.tests.test_v2_m1_k01_audit` 十项通过。
复用[窗口 6](../../../scripts/loan_kernel/k02-window-6.json)与 `ce6924add..6669b4dde` 复算，
仍为 0/2、净分钟未知。祖先关系不证明工时真实，也不授予生产切换资格。
