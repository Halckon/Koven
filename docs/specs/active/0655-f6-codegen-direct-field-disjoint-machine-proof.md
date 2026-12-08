# SPEC-0655：F6 `lang-codegen-kernel/direct_field_disjoint` 直接字段/元素不相交性与常量取反折叠双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收本切片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第二十二片） |
| 前置 Spec | [SPEC-0654](../../archive/specs/0654-f6-codegen-string-ownership-operand-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0654](../../archive/specs/0654-f6-codegen-string-ownership-operand-machine-proof.md) 推进轨道 D Batch 8，将 `crates/lang-codegen/src/ssa/verify_ownership/aliases.rs` 中的直接字段与顺序容器元素不相交判定（`DirectFields::disjoint`、`disjoint_elements_only`、`disjoint_from_receiver_field`）及 `constant_index` 的 `i32::MIN` 溢出取反折叠抽离至 `crates/lang-codegen-kernel/src/direct_field_disjoint.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_direct_field_disjoint/F6CodegenDirectFieldDisjoint.lean`）

- `pathsDisjoint_irrefl`
- `pathsDisjoint_symm`
- `pathDisjointFromReceiverField_iff_pathsDisjoint`
- `pathsDisjoint_field_element_false`
- `foldNegatedI32Index_min_with_negation_none`
- `foldNegatedI32Index_no_negation_identity`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/direct_field_disjoint_kani.rs`）

- `verify_codegen_direct_paths_irreflexive_and_symmetric`
- `verify_codegen_receiver_field_disjoint_iff_field_paths_disjoint`
- `verify_codegen_fold_negated_i32_index_no_overflow`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_direct_field_disjoint/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_direct_field_disjoint/F6CodegenDirectFieldDisjoint.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：`pathsDisjoint_field_element_false` 零外部公理，`pathDisjointFromReceiverField_iff_pathsDisjoint` 与 `foldNegatedI32Index_no_negation_identity` 仅依赖 `[propext]`，`pathsDisjoint_irrefl` 与 `foldNegatedI32Index_min_with_negation_none` 仅依赖 `[propext, Quot.sound]`，`pathsDisjoint_symm` 仅依赖 `[propext, Classical.choice, Quot.sound]`
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [ ] 接入 `parser-formal-f6.yml`，待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档
