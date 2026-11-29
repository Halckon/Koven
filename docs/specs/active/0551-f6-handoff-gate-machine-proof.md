# SPEC-0551：F6 第四十九片 `ownership_checking/handoff` 与 `const_handoff` 交接身份门双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 F6 第四十九片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 3 / Ownership Checking 形式化验证 F6 第四十九片 |
| 前置 Spec | [SPEC-0550](0550-f6-result-source-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

将普通 owned compilation unit 交接 `crates/lang-frontend/src/ownership_checking/handoff.rs` 与常量专用交接 `crates/lang-frontend/src/ownership_checking/const_handoff.rs` 共同依赖的来源门与分析身份门仲裁规则抽离至零分配共享纯内核 `crates/lang-frontend/src/ownership_checking/handoff_kernel.rs`（`validate_source_analysis_gate`、`validate_owned_handoff_gate`），保留全部既有短路求值路径，由生产代码与 Kani harness 直接共享，补齐双轨机器证明（累计至 49 片 / 300 条 Lean 4 定理 / 140 个 Kani harness）。不改变任何交接语义、错误变体或公开 Rust API。

### 1.1 证明对象与源码对应

全部 6 条 Lean 4 定理均为完整有限域（`complete finite domain`）穷举证明：

1. **`sourceError_strict_precedence`（`complete finite domain`）**：来源 index 重建失败严格优先返回 `MismatchedSource`。
2. **`handoffGate_ok_iff_all_four`（`complete finite domain`）**：完整交接门放行当且仅当来源 index 重建、名称 index、签名与 ownership 四项校验全部通过。
3. **`analysisError_exact_partition`（`complete finite domain`）**：来源重建成功时，返回 `MismatchedAnalysis` 当且仅当后三项分析身份中至少一项不匹配。
4. **`handoffGate_shortCircuit_equivalent`（`complete finite domain`）**：生产短路求值路径与非短路四元判定在语义上完全等价。
5. **`handoffGate_preserves_sourceError`（`complete finite domain`）**：二阶段门永不覆盖既有 `MismatchedSource`。
6. **`handoffGate_idempotent_with_true`（`complete finite domain`）**：二阶段门对 `ownershipOk = true` 幂等。

### 1.2 Kani 有界验证（生产共享内核）

在 `crates/lang-frontend/src/ownership_checking/handoff_kernel_kani.rs` 中提供 3 个零堆分配 harness：

- `verify_source_analysis_gate_precedence_and_exactness_exhaustive`：穷举 `bool^3` 验证来源门错误优先级与精确放行条件。
- `verify_owned_handoff_gate_composition_and_error_preservation_exhaustive`：穷举 `bool^4` 验证两阶段组合门的精确放行与错误保持。
- `verify_owned_handoff_gate_short_circuit_equivalence_exhaustive`：穷举 `bool^4` 验证短路求值与全量求值完全等价。

## 2. 证据账本

### 2.1 Lean 4 公理审计（`#print axioms` 实测）

```text
'F6HandoffGate.sourceError_strict_precedence' does not depend on any axioms
'F6HandoffGate.handoffGate_ok_iff_all_four' does not depend on any axioms
'F6HandoffGate.analysisError_exact_partition' does not depend on any axioms
'F6HandoffGate.handoffGate_shortCircuit_equivalent' does not depend on any axioms
'F6HandoffGate.handoffGate_preserves_sourceError' does not depend on any axioms
'F6HandoffGate.handoffGate_idempotent_with_true' does not depend on any axioms
```

### 2.2 诚实边界声明

本片证明覆盖 `handoff_kernel.rs` 的纯仲裁内核与对应 Lean 4 完整有限域模型，以及 Kani 在生产 Rust 代码上的全有限域符号验证；不声称对 `index_compilation_unit` 或完整 Phase 3 所有权检查器的端到端 G4 证明。
