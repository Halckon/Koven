# SPEC-0674：F6 `lang-codegen-kernel/exclusive_loan_conflict` 独占 Place 借用冲突、可空借用分支优先级与回写守卫双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收本切片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第四十一片） |
| 前置 Spec | [SPEC-0673](0673-f6-codegen-ownership-consume-gate-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0673](0673-f6-codegen-ownership-consume-gate-machine-proof.md) 推进轨道 D Batch 14，将 `crates/lang-codegen/src/ssa/verify_ownership.rs` 中的`has_exclusive_loan` 的独占冲突排除规则、`NullableLoanBranch` 的错误优先级（`LoanInactive` 优先于 `SuspendedRootUse`）与终结符回写检查守卫抽离至 `crates/lang-codegen-kernel/src/exclusive_loan_conflict.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_exclusive_loan_conflict/F6CodegenExclusiveLoanConflict.lean`）

- `placeExclusiveConflict_shared_false`
- `placeExclusiveConflict_disjoint_elements_false`
- `placeExclusiveConflict_provider_ancestor_false`
- `nullableLoanBranch_inactive_precedes_suspended`
- `nullableLoanBranch_ok_iff`
- `terminatorWritebacks_abort_or_unreachable_false`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/exclusive_loan_conflict_kani.rs`）

- `verify_place_exclusive_loan_conflict_exclusions`
- `verify_nullable_loan_branch_precedence`
- `verify_terminator_writeback_guard`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_exclusive_loan_conflict/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_exclusive_loan_conflict/F6CodegenExclusiveLoanConflict.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：`nullableLoanBranch_ok_iff` 仅依赖 `[propext]`，其余 5 条定理零外部公理
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [ ] 接入 `parser-formal-f6.yml`，待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档
