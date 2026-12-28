# SPEC-1476：K02 独立回放凭据与原函数绑定

> **性质**：实施合同 · **状态**：in-progress · **读取时机**：验证本项接管前置条件时 · **唯一真源**：本项范围与验收记录

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| Goal ID | `KOV-P3-1476` |
| 所属 Phase | Phase 3 |
| 语言规范 | [Guide v0.103](../../guide/README.md)，无语义变化 |
| 批准依据 | 用户批准持续并行推进 V2 接管，主干基点 `45004efc1`，复用已推送的 `35ff633f0` |
| 前置 Spec | [SPEC-1417](../../archive/specs/1417-k02-independent-equivalence.md) |
| 关联 ADR | [ADR-0048](../../adr/accepted/0048-lang-frontend-kernel-ownership-shadow.md) |

## 目标与边界

整单元评审不允许调换相同输入的不同函数凭据、混淆清理种类或以空分母证明准入。仅验证候选，不改变生产检查、Refine 和诊断权限。

## 验收

- [x] 先用同源替换、等总数清理分类互换与空分母复现误收，再核对原七条必测和五条排除项。
- [ ] 核对合并候选的适用 CI 及独立门禁。

## 定向验证

原实现误收同源的两条无析构凭据互换、清理总数不变的分类互换和空分母。
[凭据核销](../../../scripts/loan_kernel/phase2_replay/tests/k02_cases/admission.rs)从已验证的声明名区间读取函数名，
并要求一个单元内的凭据出自同一轮完整比对。同文不同轮的单行替换也不能通过。
根据同轮类型和已经逐项核对的根，分别计算词法析构和立即释放。
`multipleLocals` 的两次词法析构与一次立即释放不能替换为一次词法析构和两次立即释放。

`cargo test --offline --locked --manifest-path scripts/loan_kernel/phase2_replay/Cargo.toml --test k02_eligibility`
35 项通过，对应 Clippy 和格式检查通过。原七条必测与五条排除均保留，拒绝单元的 `take`
依然缺少正式清理表。凭据仅在固定清单下核对，通过的离线回归不代表已具备生产接管条件。
