# SPEC-0634：F6 `lang-codegen-kernel/inline_nullable_niche` 内联空指针优化与整数范围类型端点双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 `lang-codegen-kernel/inline_nullable_niche` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第一片） |
| 前置 Spec | [SPEC-0633](../../archive/specs/0633-f6-cli-d10-admission-failure-machine-proof.md) |
| 前置 ADR | [ADR-0043](../../adr/accepted/0043-lang-codegen-kernel-workspace-member.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [ADR-0043](../../adr/accepted/0043-lang-codegen-kernel-workspace-member.md) 启动轨道 D，新建零 LLVM、零第三方 Cargo 依赖的纯核心 workspace crate `crates/lang-codegen-kernel`，将 `crates/lang-codegen/src/ssa/types.rs` 中的 `inline_nullable_niche` 与整数范围端点校验（`add_integer_range_type` / `valid_integer_range_type`）纯算法内核抽离至 `crates/lang-codegen-kernel/src/inline_nullable_niche.rs`，并补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 codegen 外部语义或 IR 布局。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_inline_nullable/F6CodegenInlineNullable.lean`）

- `niche_true_iff_pointer_owner`
- `niche_aggregate_with_presence_none`
- `niche_unsupported_always_none`
- `rangeEndpoint_unsigned_false`
- `rangeEndpoint_32_64_valid`
- `rangeEndpoint_iff`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/inline_nullable_niche_kani.rs`）

- `verify_codegen_niche_true_iff_niche_pointer_owner_exhaustive`
- `verify_codegen_niche_presence_aggregate_rejected_exhaustive`
- `verify_codegen_integer_range_endpoint_full_u16`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明（6 条定理：`complete finite domain` 与全位宽整数边界）；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_inline_nullable/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_inline_nullable/F6CodegenInlineNullable.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CodegenInlineNullable.lean`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：`niche_aggregate_with_presence_none`、`niche_unsupported_always_none`、`rangeEndpoint_unsigned_false`、`rangeEndpoint_32_64_valid` 零公理依赖，`niche_true_iff_pointer_owner` 仅依赖 `[propext]`，`rangeEndpoint_iff` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [ ] 接入 `parser-formal-f6.yml`，待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档
