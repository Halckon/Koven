# SPEC-0644：F6 `lang-codegen-kernel/named_type_identity` 命名 SSA 类型身份与索引一致性双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收本切片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第十一片） |
| 前置 Spec | [SPEC-0643](0643-f6-codegen-callable-view-admission-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0643](0643-f6-codegen-callable-view-admission-machine-proof.md) 推进轨道 D Batch 4，将 `crates/lang-codegen/src/ssa/verify_types.rs` 中 `verify_named_identity` 的非空名称、模块内唯一性与名称索引一致性判定抽离至 `crates/lang-codegen-kernel/src/named_type_identity.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_named_identity/F6CodegenNamedIdentity.lean`）

- `valid_iff_all_conditions`
- `emptyName_invalid`
- `duplicateName_invalid`
- `indexMismatch_invalid`
- `valid_errorCount_zero`
- `errorCount_le_three`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/named_type_identity_kani.rs`）

- `verify_codegen_named_identity_valid_iff_all_hold`
- `verify_codegen_named_identity_error_count_bounded`
- `verify_codegen_named_identity_empty_name_always_invalid`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_named_identity/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_named_identity/F6CodegenNamedIdentity.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：`duplicateName_invalid`、`indexMismatch_invalid`、`valid_errorCount_zero`、`errorCount_le_three` 仅依赖 `[propext]`，`valid_iff_all_conditions`、`emptyName_invalid` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #696 远端主 CI 与 F6 双轨作业验收合入 `main@215c49d01` 归档
