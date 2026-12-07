# SPEC-0648：F6 `lang-codegen-kernel/inout_alias_disjointness` `inout` 独占借用不相交性与写回激活门禁双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收本切片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第十五片） |
| 前置 Spec | [SPEC-0647](0647-f6-codegen-map-container-admission-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0647](0647-f6-codegen-map-container-admission-machine-proof.md) 推进轨道 D Batch 5，将 `crates/lang-codegen/src/ssa/verify_ownership/inout.rs` 中的调用期独占借用不相交判定、本地 `MoveOnly` 根写回需求及指令读值阻塞门禁抽离至 `crates/lang-codegen-kernel/src/inout_alias_disjointness.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_inout_alias/F6CodegenInoutAlias.lean`）

- `disjoint_sameLoan_false`
- `disjoint_nonOverlapping_true`
- `disjoint_overlap_iff_directFieldsDisjoint`
- `requiresWriteback_iff_localMoveOnly`
- `activateWriteback_iff_available_and_fresh`
- `valueBlocked_iff_pending_and_not_take`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/inout_alias_disjointness_kani.rs`）

- `verify_codegen_inout_loan_disjoint_iff`
- `verify_codegen_inout_writeback_activation_iff`
- `verify_codegen_inout_value_blocked_iff`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_inout_alias/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_inout_alias/F6CodegenInoutAlias.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：6 条定理全部仅依赖 `[propext]`
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #696 远端主 CI 与 F6 双轨作业验收合入 `main@215c49d01` 归档
