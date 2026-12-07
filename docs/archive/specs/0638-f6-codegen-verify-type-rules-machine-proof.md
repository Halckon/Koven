# SPEC-0638：F6 `lang-codegen-kernel/ssa_verify_type_rules` SSA 类型校验位宽、签名返回与 Map 键门禁双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-codegen-kernel/ssa_verify_type_rules` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第五片） |
| 前置 Spec | [SPEC-0637](0637-f6-codegen-layout-align-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0637](0637-f6-codegen-layout-align-machine-proof.md) 推进轨道 D Batch 2，将 `crates/lang-codegen/src/ssa/verify_types.rs` 中的整数位宽范围（`1..=128`）、可调用签名返回形态（`return_count <= 1` 与 `never_returns` 互斥）及 Hashable `MapContainer` 键类型准入纯算法内核抽离至 `crates/lang-codegen-kernel/src/ssa_verify_type_rules.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 verifier 诊断或拒绝语义。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_verify_type_rules/F6CodegenVerifyTypeRules.lean`）

- `validIntBits_iff`
- `validIntBits_zero_and_gt128_false`
- `sigShape_tooManyReturns_precedence`
- `sigShape_neverReturns_rejects_one`
- `sigShape_ok_iff`
- `mapKey_supported_iff`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/ssa_verify_type_rules_kani.rs`）

- `verify_codegen_valid_int_bits_full_u16`
- `verify_codegen_callable_sig_shape_full_usize`
- `verify_codegen_map_key_kind_exhaustive`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_verify_type_rules/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_verify_type_rules/F6CodegenVerifyTypeRules.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CodegenVerifyTypeRules.lean`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：`sigShape_neverReturns_rejects_one`、`mapKey_supported_iff` 零公理依赖，`validIntBits_iff`、`validIntBits_zero_and_gt128_false`、`sigShape_tooManyReturns_precedence` 仅依赖 `[propext]`，`sigShape_ok_iff` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #696 远端主 CI 与 F6 双轨作业验收合入 `main@215c49d01` 归档
