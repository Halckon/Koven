# SPEC-0643：F6 `lang-codegen-kernel/callable_view_admission` `CallableView` 参数、返回与存储槽位准入双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收本切片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第十片） |
| 前置 Spec | [SPEC-0642](0642-f6-codegen-deinit-signature-gate-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0642](0642-f6-codegen-deinit-signature-gate-machine-proof.md) 推进轨道 D Batch 4，将 `crates/lang-codegen/src/ssa/verify_types.rs` 中的 `CallableView` 参数传递、禁止返回及类型嵌入槽位准入规则抽离至 `crates/lang-codegen-kernel/src/callable_view_admission.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有类型校验错误信息或语义。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_callable_view/F6CodegenCallableView.lean`）

- `param_sharedLoan_allowed`
- `param_exclusiveLoan_rejected`
- `param_value_rejected`
- `param_place_rejected`
- `return_always_rejected`
- `slot_iff_sharedClosureCapture`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/callable_view_admission_kani.rs`）

- `verify_codegen_callable_view_param_only_shared_loan`
- `verify_codegen_callable_view_return_always_rejected`
- `verify_codegen_callable_view_slot_only_shared_capture`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_callable_view/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_callable_view/F6CodegenCallableView.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：`param_sharedLoan_allowed`、`param_exclusiveLoan_rejected`、`param_value_rejected`、`param_place_rejected`、`return_always_rejected` 零外部公理，`slot_iff_sharedClosureCapture` 仅依赖 `[propext]`
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #696 远端主 CI 与 F6 双轨作业验收合入 `main@215c49d01` 归档
