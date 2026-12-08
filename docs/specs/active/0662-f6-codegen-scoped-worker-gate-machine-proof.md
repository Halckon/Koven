# SPEC-0662：F6 `lang-codegen-kernel/scoped_worker_gate` 作用域可调用包打包形态与 Worker 签名头准入双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收本切片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第二十九片） |
| 前置 Spec | [SPEC-0661](0661-f6-codegen-borrow-return-gate-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0661](0661-f6-codegen-borrow-return-gate-machine-proof.md) 推进轨道 D Batch 10，将 `crates/lang-codegen/src/ssa/verify/scoped_owning_callable.rs` 中的`PackScopedOwningCallable` 打包形态门禁（`verify_pack`）与直调 Worker 签名头约束（`worker_parameters`）抽离至 `crates/lang-codegen-kernel/src/scoped_worker_gate.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_scoped_worker_gate/F6CodegenScopedWorkerGate.lean`）

- `scopedPackValid_iff`
- `scopedPackValid_neverReturns_false`
- `scopedPackValid_emptyCaptures_false`
- `scopedWorker_twoOwners_requires_distinct`
- `scopedWorker_oneOwner_ignores_distinct`
- `scopedWorker_receiver_rejected`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/scoped_worker_gate_kani.rs`）

- `verify_codegen_scoped_pack_shape_valid_iff`
- `verify_codegen_scoped_worker_two_owners_require_distinct`
- `verify_codegen_scoped_worker_one_owner_ignores_distinct`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_scoped_worker_gate/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_scoped_worker_gate/F6CodegenScopedWorkerGate.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：`scopedWorker_twoOwners_requires_distinct` 仅依赖 `[propext, Quot.sound]`，其余 5 条定理仅依赖 `[propext]`
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [ ] 接入 `parser-formal-f6.yml`，待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档
