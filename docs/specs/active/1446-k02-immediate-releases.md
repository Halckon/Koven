# SPEC-1446：K02 同槽纯移动值的释放计数

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1446` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 2026-12-27 用户要求持续并行推进 V2 接管计划，基点 `45004efc1` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

核对单块同槽多次初始化与公开释放动作。若真实发布支持逐次计数，修正只读对照中的去重漏检。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 用同槽替换和移出后重建区分次数与符号集合，保留多块对照原边界。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

同一纯移动变量初始化后连续覆盖两次，前端与内核各有三次释放，原影子去重后只报一次。
[只读对照](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02.rs)保留单块下相同符号的重复项。
[定向反例](../../../crates/lang-frontend/src/ownership_checking/kernel_projection/shadow/k02/immediate_tests.rs)包括
移出后重建、嵌套作用域、删除一次清理和不变更总数但错挂另一符号。多块与闭包继续比较集合。

复用[三步矩阵](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/matrix.rs)去除析构器。
64 例中 46 例接受，调用方共 126 次纯移动释放。18 例拒绝，保留整单元未发布边界。
前端 K02 单测 3 项、ownership_k02_shadow_contract 10 项、离线矩阵 2 项和对应 Clippy、格式检查通过。
