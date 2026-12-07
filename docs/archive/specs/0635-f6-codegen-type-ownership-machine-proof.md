# SPEC-0635：F6 `lang-codegen-kernel/ssa_type_ownership` 聚合类型所有权格合并律双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-codegen-kernel/ssa_type_ownership` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第二片） |
| 前置 Spec | [SPEC-0634](0634-f6-codegen-inline-nullable-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0634](0634-f6-codegen-inline-nullable-machine-proof.md) 推进轨道 D，将 `crates/lang-codegen/src/ssa/types.rs` 中的聚合类型所有权合并（`aggregate_ownership`）纯算法内核抽离至 `crates/lang-codegen-kernel/src/ssa_type_ownership.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 codegen 外部语义或类型表示。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_type_ownership/F6CodegenTypeOwnership.lean`）

- `joinOwn_comm`
- `joinOwn_assoc`
- `joinOwn_idem`
- `joinOwn_moveOnly_absorbing`
- `foldOwn_nil`
- `foldOwn_moveOnly_iff`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/ssa_type_ownership_kani.rs`）

- `verify_codegen_ownership_join_lattice_laws_exhaustive`
- `verify_codegen_fold_aggregate_moveonly_iff_any_exhaustive`
- `verify_codegen_fold_empty_is_copyable`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明（含任意长度列表 `foldOwn_moveOnly_iff` 归纳证明与半格代数律）；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_type_ownership/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_type_ownership/F6CodegenTypeOwnership.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CodegenTypeOwnership.lean`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：`joinOwn_comm`、`joinOwn_assoc`、`joinOwn_idem`、`joinOwn_moveOnly_absorbing`、`foldOwn_nil` 零公理依赖，`foldOwn_moveOnly_iff` 仅依赖 `[propext]`
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #696 远端主 CI 与 F6 双轨作业验收合入 `main@215c49d01` 归档
