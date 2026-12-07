# SPEC-0659：F6 `lang-codegen-kernel/root_exchange_gate` 根交换精确来源、字段交换冲突与操作数不相交双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收本切片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第二十六片） |
| 前置 Spec | [SPEC-0658](0658-f6-codegen-receiver-field-gate-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0658](0658-f6-codegen-receiver-field-gate-machine-proof.md) 推进轨道 D Batch 9，将 `crates/lang-codegen/src/ssa/verify_ownership/root_exchange.rs` 中的`root_exchange` 精确来源预检与操作数不相交门禁及 `field_exchange` 活动借用冲突裁决抽离至 `crates/lang-codegen-kernel/src/root_exchange_gate.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_root_exchange_gate/F6CodegenRootExchangeGate.lean`）

- `exactProvenanceValid_iff`
- `exactProvenanceValid_empty_false`
- `fieldExchangeLoanConflicts_same_false`
- `fieldExchangeLoanConflicts_disjoint_false`
- `rootSwapOperandsDisjoint_iff`
- `rootSwapOperandsDisjoint_overlap_false`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/root_exchange_gate_kani.rs`）

- `verify_codegen_exact_provenance_valid_iff`
- `verify_codegen_field_exchange_loan_conflicts_exhaustive`
- `verify_codegen_root_swap_operands_disjoint_iff`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_root_exchange_gate/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_root_exchange_gate/F6CodegenRootExchangeGate.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：`rootSwapOperandsDisjoint_iff` 仅依赖 `[propext, Quot.sound]`，其余 5 条定理仅依赖 `[propext]`
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [ ] 接入 `parser-formal-f6.yml`，待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档
