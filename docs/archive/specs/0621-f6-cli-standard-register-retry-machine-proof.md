# SPEC-0621：F6 `lang-cli-kernel/standard_register_retry` 标准源码重名避让鸽笼界与有界重试双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-cli-kernel/standard_register_retry` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-cli-kernel` 形式化验证（轨道 C 第三十三片） |
| 前置 Spec | [SPEC-0620](0620-f6-cli-linker-driver-args-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0620](0620-f6-cli-linker-driver-args-machine-proof.md) 推进轨道 C，将 `crates/lang-cli/src/standard_sources.rs` 中的纯算法内核抽离至零 LLVM、零外部依赖的 `crates/lang-cli-kernel/src/standard_register_retry.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 CLI 外部语义或错误处理行为。

### 1.1 Lean 4 定理清单（`formal/parser/f6_cli_standard_register_retry/F6CliStandardRegisterRetry.lean`）

  - `maxAttempts_gt_existing`
  - `maxAttempts_zero_is_one`
  - `shouldRetry_non_dup_false`
  - `shouldRetry_zero_suffix_false`
  - `shouldRetry_past_existing_false`
  - `shouldRetry_in_range_true`

### 1.2 Kani 有界验证（`crates/lang-cli-kernel/src/standard_register_retry_kani.rs`）

- `verify_cli_standard_register_pigeonhole_bound_full_usize`
- `verify_cli_standard_register_non_duplicate_never_retries_full_usize`
- `verify_cli_standard_register_retry_iff_full_usize`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明（6 条定理（5 `unbounded` + 1 `complete finite domain`））；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-cli-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_cli_standard_register_retry/` 零 Mathlib。
- 不修改任何文件系统 I/O、进程拉起或诊断输出文案。

## 3. 验收清单

- [x] `formal/parser/f6_cli_standard_register_retry/F6CliStandardRegisterRetry.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CliStandardRegisterRetry.lean`（6 条定理（5 `unbounded` + 1 `complete finite domain`），零 `sorry`、零警告）；`#print axioms` 实测：`maxAttempts_zero_is_one`、`shouldRetry_non_dup_false` 与 `shouldRetry_zero_suffix_false` 零公理依赖，`shouldRetry_in_range_true` 仅依赖 `[propext]`，`maxAttempts_gt_existing` 与 `shouldRetry_past_existing_false` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-cli-kernel` 全量单测、`cargo clippy -p lang-cli-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #639 远端主 CI 与 F6 双轨作业验收合入 `main@ab09e64a5` 归档
