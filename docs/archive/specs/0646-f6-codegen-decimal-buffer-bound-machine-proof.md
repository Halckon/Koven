# SPEC-0646：F6 `lang-codegen-kernel/decimal_buffer_bound` LLVM 十进制格式化缓冲区上界与位数计数双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收本切片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-codegen-kernel` 形式化验证（轨道 D 第十三片） |
| 前置 Spec | [SPEC-0645](0645-f6-codegen-closure-capture-slots-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0645](0645-f6-codegen-closure-capture-slots-machine-proof.md) 推进轨道 D Batch 5，将 `crates/lang-codegen/src/llvm/decimal.rs` 中的 `BUFFER_BYTES = 21` 常量、有符号/无符号 64 位整数十进制位数上界及后缀长度计算抽离至 `crates/lang-codegen-kernel/src/decimal_buffer_bound.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。

### 1.1 Lean 4 定理清单（`formal/parser/f6_codegen_decimal_buffer/F6CodegenDecimalBuffer.lean`）

- `bufferBytes_eq_21`
- `u64_digits_fit_buffer`
- `i64_signed_digits_fit_buffer`
- `suffixLength_some_iff_le`
- `suffixLength_add_start`
- `digitCount_bounds`

### 1.2 Kani 有界验证（`crates/lang-codegen-kernel/src/decimal_buffer_bound_kani.rs`）

- `verify_codegen_decimal_digit_count_u64_bounds`
- `verify_codegen_decimal_signed_i64_fits_buffer`
- `verify_codegen_decimal_suffix_length_complement`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-codegen-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_codegen_decimal_buffer/` 零 Mathlib。
- 本机沙盒无 `/opt/homebrew/opt/llvm` 访问权限，`crates/lang-codegen` 接线编译与全量测试由远端双宿主 CI（LLVM 21.1）实跑验收。

## 3. 验收清单

- [x] `formal/parser/f6_codegen_decimal_buffer/F6CodegenDecimalBuffer.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true`（6 条定理，零 `sorry`、零警告）；`#print axioms` 实测：`bufferBytes_eq_21`、`u64_digits_fit_buffer`、`i64_signed_digits_fit_buffer` 零外部公理，`suffixLength_some_iff_le` 仅依赖 `[propext]`，`suffixLength_add_start` 仅依赖 `[propext, Quot.sound]`，`digitCount_bounds` 仅依赖 `[propext, Classical.choice, Quot.sound]`
- [x] `crates/lang-codegen-kernel` 全量单测、`cargo clippy -p lang-codegen-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #696 远端主 CI 与 F6 双轨作业验收合入 `main@215c49d01` 归档
