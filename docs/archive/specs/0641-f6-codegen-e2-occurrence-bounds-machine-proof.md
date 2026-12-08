# SPEC-0641：F6 `lang-codegen-kernel/e2_occurrence_bounds` E2 双源出现基数与键映射双射双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-codegen-kernel/e2_occurrence_bounds` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第八片） |
| 前置 Spec | [SPEC-0640](0640-f6-codegen-tagged-union-storage-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0640](0640-f6-codegen-tagged-union-storage-machine-proof.md) 推进轨道 D Batch 3，将 `crates/lang-codegen/src/ssa/e2_occurrences.rs` 中的 `Occurrences` 基数分类（`1 | 2`）与 `EntryKeys::resolve` 双向键-函数双射不变量抽离至 `crates/lang-codegen-kernel/src/e2_occurrence_bounds.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 E2 调用解析或去重行为。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_e2_occurrences/F6CodegenE2Occurrences.lean`）

- `classifyArity_some_iff`
- `classifyArity_zero_and_ge3_none`
- `arityCount_classify_roundtrip`
- `pairBijective_iff_eq`
- `pairBijective_refl`
- `callerSlot_bounds_exact`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/e2_occurrence_bounds_kani.rs`）

- `verify_codegen_e2_occurrence_arity_full_usize`
- `verify_codegen_e2_pair_bijective_exhaustive`
- `verify_codegen_e2_caller_slot_bounds_full_usize`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_e2_occurrences/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_e2_occurrences/F6CodegenE2Occurrences.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CodegenE2Occurrences.lean`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：`arityCount_classify_roundtrip`、`pairBijective_iff_eq`、`pairBijective_refl` 零公理依赖，`classifyArity_some_iff`、`callerSlot_bounds_exact` 仅依赖 `[propext]`，`classifyArity_zero_and_ge3_none` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #696 远端主 CI 与 F6 双轨作业验收合入 `main@215c49d01` 归档
