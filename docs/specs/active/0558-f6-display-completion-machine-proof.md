# SPEC-0558：F6 第五十六片 `analysis/unit_display_completion` 隐式 Display 补全身份门、资格门与调用派发过滤双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第五十六片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Analysis / Display Completion 形式化验证 F6 第五十六片 |
| 前置 Spec | [SPEC-0557](0557-f6-final-admission-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将 `crates/lang-frontend/src/analysis/unit_display_completion.rs` 中隐式 `Display` 补全的身份门、资格门与显式调用派发过滤抽离至零分配共享纯内核 `crates/lang-frontend/src/analysis/unit_display_completion_kernel.rs`（`analysis/` 模块首片 F6 双轨证明），完整保留严格短路求值语义，由生产代码与 Kani harness 直接共享（累计 **56 片 / 342 条 Lean 4 定理 / 161 个 Kani harness**）。不改变任何补全行为或公开 Rust API。

### 1.1 证明对象与源码对应

共 6 条 Lean 4 定理（全部 6 条为 `complete finite domain`）：

1. **`identityValid_exact`（`complete finite domain`）**：身份门为真当且仅当 `typed` 兼容性与 `owned` 原始类型匹配同时成立。
2. **`completionEligible_exact`（`complete finite domain`）**：资格门为真当且仅当类型事实有效、无诊断、无 deferred 且基础/常量能力至少其一成立。
3. **`completionEligible_symmetric_capabilities`（`complete finite domain`）**：资格门关于基础类型能力与常量控制能力对称。
4. **`explicitCall_notEntered_always_false`（`complete finite domain`）**：未进入的调用点恒被排除。
5. **`explicitCall_someFalse_always_false`（`complete finite domain`）**：`mayDispatch = some false` 时恒被排除。
6. **`explicitCall_entered_exact`（`complete finite domain`）**：已进入调用点被保留当且仅当 `mayDispatch ≠ some false`。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/analysis/unit_display_completion_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_display_completion_identity_gate_short_circuit_exhaustive`：全布尔域验证身份门精确性与短路回调。
- `verify_display_completion_eligible_gate_short_circuit_exhaustive`：全布尔域验证 5 项资格门精确性与全部 4 级短路回调。
- `verify_should_include_explicit_call_short_circuit_exhaustive`：全 `Bool × Option<Bool>` 域验证调用派发过滤精确性与未进入短路。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6DisplayCompletion.identityValid_exact' depends on axioms: [propext]
'F6DisplayCompletion.completionEligible_exact' depends on axioms: [propext]
'F6DisplayCompletion.completionEligible_symmetric_capabilities' does not depend on any axioms
'F6DisplayCompletion.explicitCall_notEntered_always_false' does not depend on any axioms
'F6DisplayCompletion.explicitCall_someFalse_always_false' does not depend on any axioms
'F6DisplayCompletion.explicitCall_entered_exact' depends on axioms: [propext]
```

### 2.2 诚实边界声明

本片证明覆盖 `unit_display_completion_kernel.rs` 的纯控制门内核与对应 Lean 4 有限域模型，以及 Kani 在生产 Rust 代码上的穷举验证；不声称对 `check_types_with_completed_calls` 重求值或 `BTreeMap` 收集的端到端 G4 证明。
