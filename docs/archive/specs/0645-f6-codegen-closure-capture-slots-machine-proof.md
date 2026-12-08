# SPEC-0645：F6 `lang-codegen-kernel/closure_capture_slots` 具体闭包捕获与环境聚合槽位匹配双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收本切片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第十二片） |
| 前置 Spec | [SPEC-0644](0644-f6-codegen-named-type-identity-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0644](0644-f6-codegen-named-type-identity-machine-proof.md) 推进轨道 D Batch 4，将 `crates/lang-codegen/src/ssa/verify_types.rs` 中 `ConcreteClosure` 非空捕获、环境聚合存在性与槽位数量匹配逻辑抽离至 `crates/lang-codegen-kernel/src/closure_capture_slots.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_closure_slots/F6CodegenClosureSlots.lean`）

- `zeroCaptures_flagged_empty`
- `missingEnv_reported`
- `countMismatch_reported`
- `validEnv_iff_some_eq`
- `nonEmpty_validEnv_has_positive_slots`
- `slotAligned_iff_true`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/closure_capture_slots_kani.rs`）

- `verify_codegen_closure_header_valid_iff_eq`
- `verify_codegen_closure_header_missing_env`
- `verify_codegen_closure_slot_aligned_iff`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_closure_slots/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_closure_slots/F6CodegenClosureSlots.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：`missingEnv_reported`、`slotAligned_iff_true` 仅依赖 `[propext]`，`zeroCaptures_flagged_empty`、`countMismatch_reported`、`validEnv_iff_some_eq`、`nonEmpty_validEnv_has_positive_slots` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #696 远端主 CI 与 F6 双轨作业验收合入 `main@215c49d01` 归档
