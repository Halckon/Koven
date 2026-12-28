# SPEC-1440：K02 维护成本与逐笔归因复核

> **性质**：实施合同 · **状态**：done · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | done |
| Goal ID | `KOV-P3-1440` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `6669b4dde` |
| 前置 Spec | [SPEC-1409](../../archive/specs/1409-m1-k02-window-four.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

沿用 M1 自动筛查，为实际可被直线诊断接管替代的修复核对配对工时。保留分母，避免把行数当作工时。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 按完整提交核对窗口内每项修复，拒绝重复、缺失、跨窗口和非法成本。未测、无可比修复和净节省分开报告。
- [x] [#1000 验收](https://github.com/Halckon/Koven/actions/runs/52119172824) `36b8207cb` 的两端定向测试、Clippy、Linux Preview、F5 与 Kernel 通过。macOS Preview 未取得执行机，消费跳过，汇总未通过。用户明确豁免该项后合入 `45004efc1`，不作双宿主发行证据。

## 定向验证

运行 `python3 -B scripts/v2_m1_k01_audit.py --range ce6924add..6669b4dde --k02-review scripts/loan_kernel/k02-window-6.json --markdown`。
16 笔非合并提交，2 笔修复均被自动筛中。[逐笔复核](../../../scripts/loan_kernel/k02-window-6.json)
确认两者均超出直线整值诊断。可比修复 0/2，工时未知。自动初筛与配对结论独立。
运行 `python3 -B -m unittest scripts.tests.test_v2_k02_costs scripts.tests.test_v2_m1_k01_audit`，
原有四项与新增五项通过。成本正反例是合成输入，不作为主干测量。

复核后将窗口两端解析成完整提交号。缩短到同样含两笔修复的八笔提交窗口时拒绝沿用原账本。
重复工时字段也会拒绝。成本计算和边界见[窗口 6 评审](../../proposals/v2-k02-unit-review.md)。
