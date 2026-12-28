# SPEC-1482：K02 直线整根转移与失败写入诊断候选

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1482` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `bce317fdd` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

复用整根转移矩阵和离线诊断构造器，在局部绑定和整根赋值读取已移出的值时核对同一单元的完整诊断与后续错误恢复。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 按当前名称与操作数验证转移两端，区分调用与非调用的形参标签，覆盖错槽、首次移出和失败写入不改变目标历史。保持原始准入分母和整份回退。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

[离线候选](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/candidate.rs)沿用完整拒绝序列、
同轮名称和类型。沿用 [transfer_matches](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/equivalence.rs)
核对整根操作数及源码区间。限于单块、无临时槽的已测直线程序。新绑定按形参与局部建槽顺序核对，
赋值核对现有目标声明。两者都只标注历史移出点，后续调用按原规则标注已选形参。

在[整根矩阵](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/matrix.rs)中，
原构造器遇到两类失败读取都因要求直接调用而拒绝。修复后沿用目标存活和目标已移出的两种赋值用例，
另测新绑定错误和后续调用。改写赋值目标或把新绑定指向随后才声明的同型槽，内核拒绝序列不变，
候选构造均会拒绝。三组完整诊断对象与正式前端一致，未发布交付和清理表。

`cargo test --offline --locked --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test k02_eligibility`
43 项通过。对应 Clippy 与格式检查通过。没有扩大原始七条准入清单、开启生产路径或运行本地全量测试。
