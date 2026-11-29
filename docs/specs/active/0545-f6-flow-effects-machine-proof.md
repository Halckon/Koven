# SPEC-0545：F6 第四十五片 `type_checking/flow_effects` 布尔抽象代数、反向需求与流版本恢复双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第四十五片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 2 / Type Checking 形式化验证 F6 第四十五片 |
| 前置 Spec | [SPEC-0544](0544-f6-source-authority-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/type_checking/flow_effects.rs` 与 `crates/lang-frontend/src/type_checking/flow_effects/result_edges.rs` 共同依赖的布尔抽象结果代数（`boolean_literal_outcomes`、`negate_outcomes`、`logical_and_outcomes`、`logical_or_outcomes`）、右操作数旁路判定（`rhs_is_bypassed`）、短路表达式反向边需求传播（`logical_and_child_demands`、`logical_or_child_demands`）与旁路流版本恢复守卫（`can_restore_bypassed_version`）抽离至零分配共享纯内核 `crates/lang-frontend/src/type_checking/flow_effects_kernel.rs`，由生产代码与 Kani harness 直接共享，补齐双轨机器证明（累计至 45 片 / 276 条 Lean 4 定理 / 128 个 Kani harness）。不改变任何流敏感分析语义或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（1 条 `unbounded` + 5 条 `complete finite domain`）：

1. **`canRestoreBypassedVersion_exact`（`unbounded`）**：对任意上限 `maxVersion : Nat` 与任意 `previous, current : Option Nat`，旁路版本可恢复当且仅当当前版本未饱和且严格大于进入前版本。
2. **`booleanOutcomes_demorgan_and_involutive`（`complete finite domain`）**：逻辑非在抽象结果域上对合，且短路 `&&` 与 `||` 满足德摩根律。
3. **`booleanOutcomes_and_or_associative`（`complete finite domain`）**：短路 `&&` 与 `||` 在抽象结果域上均满足结合律。
4. **`rhsIsBypassed_implies_rhs_irrelevant`（`complete finite domain`）**：当 `rhsIsBypassed` 成立时，右操作数的抽象布尔结果完全不影响整体结果。
5. **`childDemands_empty_and_bypass_zero`（`complete finite domain`）**：空需求向左右子表达式传播全 `false`，且当左侧无法进入右侧时右子需求恒归零。
6. **`childDemands_demorgan_duality`（`complete finite domain`）**：`&&` 与 `||` 的反向边需求传播在逻辑非下满足精确德摩根对偶。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/type_checking/flow_effects_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_boolean_outcomes_algebra_demorgan_and_assoc_exhaustive`：穷举全部 `(bool, bool)` 三元组验证字面量/逻辑非对合、德摩根律、结合律与旁路无关性。
- `verify_boolean_edge_child_demands_soundness_and_duality_exhaustive`：穷举全部目标需求与操作数抽象结果验证空需求归零、旁路裁剪与德摩根对偶。
- `verify_can_restore_bypassed_version_full_u64_domain`：在全 64 位 `Option<u64> × Option<u64>` 符号域上验证饱和态排斥与严格单调恢复守卫。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6FlowEffects.canRestoreBypassedVersion_exact' depends on axioms: [propext]
'F6FlowEffects.booleanOutcomes_demorgan_and_involutive' does not depend on any axioms
'F6FlowEffects.booleanOutcomes_and_or_associative' does not depend on any axioms
'F6FlowEffects.rhsIsBypassed_implies_rhs_irrelevant' does not depend on any axioms
'F6FlowEffects.childDemands_empty_and_bypass_zero' does not depend on any axioms
'F6FlowEffects.childDemands_demorgan_duality' does not depend on any axioms
```

### 2.2 诚实边界声明

本片证明覆盖 `flow_effects_kernel.rs` 的纯规则内核与对应 Lean 4 抽象模型（其中 1 条为无界自然数定理，5 条为完整有限域定理），以及 Kani 在生产 Rust 代码上的全 64 位/有限域符号验证；不声称对完整 AST 写入扫描器或 Phase 2 类型检查器的端到端 G4 证明。
