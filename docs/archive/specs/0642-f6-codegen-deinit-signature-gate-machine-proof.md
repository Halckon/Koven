# SPEC-0642：F6 `lang-codegen-kernel/deinit_signature_gate` `deinit` 析构签名与入口参数门禁双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-codegen-kernel/deinit_signature_gate` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第九片） |
| 前置 Spec | [SPEC-0641](0641-f6-codegen-e2-occurrence-bounds-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0641](0641-f6-codegen-e2-occurrence-bounds-machine-proof.md) 推进轨道 D Batch 3，将 `crates/lang-codegen/src/ssa/types.rs` 中的 `valid_deinit_signature` 纯判定内核抽离至 `crates/lang-codegen-kernel/src/deinit_signature_gate.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 `deinit` 注册或验证行为。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_deinit_gate/F6CodegenDeinitGate.lean`）

- `deinitContract_iff_all_five`
- `deinitContract_nonHeap_false`
- `deinitContract_nonShared_false`
- `deinitContract_nonEmptyReturn_false`
- `deinitContract_neverReturns_false`
- `deinitContract_paramMismatch_false`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/deinit_signature_gate_kani.rs`）

- `verify_codegen_deinit_contract_iff_all_five_full_usize`
- `verify_codegen_deinit_non_heap_rejected_full_usize`
- `verify_codegen_deinit_non_empty_return_rejected_full_usize`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_deinit_gate/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_deinit_gate/F6CodegenDeinitGate.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CodegenDeinitGate.lean`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：`deinitContract_nonHeap_false`、`deinitContract_nonShared_false`、`deinitContract_neverReturns_false`、`deinitContract_paramMismatch_false` 仅依赖 `[propext]`，`deinitContract_iff_all_five`、`deinitContract_nonEmptyReturn_false` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #696 远端主 CI 与 F6 双轨作业验收合入 `main@215c49d01` 归档
