# SPEC-0589：F6 `lang-cli-kernel/native_args` 单文件子进程退出码映射与清理状态守卫双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收 `lang-cli-kernel/native_args` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-cli-kernel` 形式化验证（轨道 C 第七片） |
| 前置 Spec | [SPEC-0588](../../archive/specs/0588-f6-cli-check-args-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0588](../../archive/specs/0588-f6-cli-check-args-machine-proof.md) 推进轨道 C，对 `crates/lang-cli/src/native_command.rs` 的子进程原始退出码/Unix 信号映射（Guide v0.46 D9：`0..=255` 原样保留、信号映射 `128 + signal`、缺失回退 `1`）与单文件 `kovenc run` 清理失败退出码守卫（仅在原状态为 `0` 时升级为 `2`，永不掩盖非零退出码）抽离至 `crates/lang-cli-kernel/src/native_args.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 `kovenc build` / `kovenc run` 行为或退出码。

### 1.1 证明对象与源码对应

- `child_exit_status_from_raw`（`lang-cli-kernel::native_args` ↔ `native_command.rs`）：
  - **定理 1（`childExitStatus_code_in_u8`，`unbounded`）**：合法退出码 `c ≤ 255` 原样保留，不受信号字段影响。
  - **定理 2（`childExitStatus_signal_in_range`，`unbounded`）**：无退出码且 POSIX 信号 `s ≤ 127` 时映射为 `128 + s`。
  - **定理 3（`childExitStatus_none_is_one`，`complete finite domain`）**：退出码与信号均缺失时默认返回 `1`。
- `status_after_run_cleanup`（`lang-cli-kernel::native_args` ↔ `native_command.rs`）：
  - **定理 4（`cleanupStatus_preserves_nonzero`，`unbounded`）**：任意非零退出码在清理成功或失败时均原样保留。
  - **定理 5（`cleanupStatus_zero_failure_is_two`，`complete finite domain`）**：退出码 `0` 遭遇清理失败时升级为 `2`。
  - **定理 6（`cleanupStatus_ok_preserves`，`unbounded`）**：清理成功时原样保留任意退出码。

### 1.2 Kani 有界验证（零 LLVM 子 crate 直接验证）

在 `crates/lang-cli-kernel/src/native_args_kani.rs` 提供 3 个 harness（`cargo kani -p lang-cli-kernel --lib`）：
- `verify_cli_native_child_exit_status_full_i32`
- `verify_cli_native_run_cleanup_status_full_u8`
- `verify_cli_native_run_cleanup_never_masks_failure`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 4 条定理为 `proved (model, unbounded)`、2 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-cli-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_cli_native_args/` 零 Mathlib。
- 不修改任何进程拉起、临时目录清理或信号恢复系统调用边界。

## 3. 验收清单

- [x] `formal/parser/f6_cli_native_args/F6CliNativeArgs.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CliNativeArgs.lean`（6 条定理：4 `unbounded` + 2 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`childExitStatus_none_is_one` 与 `cleanupStatus_zero_failure_is_two` 零公理依赖，`childExitStatus_code_in_u8`、`childExitStatus_signal_in_range` 与 `cleanupStatus_ok_preserves` 仅依赖 `[propext]`，`cleanupStatus_preserves_nonzero` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-cli-kernel` 全量单测、`cargo clippy -p lang-cli-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [ ] 接入 `parser-formal-f6.yml`，待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档
