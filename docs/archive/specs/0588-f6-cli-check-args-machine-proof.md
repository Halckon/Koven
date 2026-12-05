# SPEC-0588：F6 `lang-cli-kernel/check_args` 检查子命令参数分类与退出码双射双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-cli-kernel/check_args` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-cli-kernel` 形式化验证（轨道 C 第六片） |
| 前置 Spec | [SPEC-0587](0587-f6-cli-format-args-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0587](0587-f6-cli-format-args-machine-proof.md) 推进轨道 C，对 `crates/lang-cli/src/check_command.rs` 的 `kovenc check` 参数形态分类（单参源文件路径、两参 `--project <dir>`、三参 `<file> --source-root <dir>` 及非法参数/超长参数拒绝）与检查退出码映射（`Ok -> 0`、`CheckFailed -> 1`、`CliOrIoError -> 2`）抽离至 `crates/lang-cli-kernel/src/check_args.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 `kovenc check` 参数解析、错误提示或退出码行为。

### 1.1 证明对象与源码对应

- `classify_check_args`（`lang-cli-kernel::check_args` ↔ `check_command.rs`）：
  - **定理 1（`classifyCheckArgs_zero`，`complete finite domain`）**：空参数恒报缺少目标参数。
  - **定理 2（`classifyCheckArgs_project`，`complete finite domain`）**：两参 `--project <dir>` 恒归类为项目检查模式。
  - **定理 3（`classifyCheckArgs_source_with_root`，`complete finite domain`）**：三参 `<file> --source-root <dir>` 恒归类为带源码根的单文件检查模式。
  - **定理 4（`classifyCheckArgs_ge_four_rejects`，`unbounded`）**：参数个数 `≥ 4` 恒报错拒绝。
- `check_exit_code`（`lang-cli-kernel::check_args` ↔ `check_command.rs`）：
  - **定理 5（`checkExitCode_injective`，`complete finite domain`）**：三种检查结果到退出码的映射单射。
  - **定理 6（`checkExitCode_le_two`，`unbounded`）**：任意检查结果的退出码恒满足 `≤ 2`。

### 1.2 Kani 有界验证（零 LLVM 子 crate 直接验证）

在 `crates/lang-cli-kernel/src/check_args_kani.rs` 提供 3 个 harness（`cargo kani -p lang-cli-kernel --lib`）：
- `verify_cli_check_args_classification_full_usize`
- `verify_cli_check_args_arity_bounds`
- `verify_cli_check_exit_code_bijection`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 2 条定理为 `proved (model, unbounded)`、4 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_cli_check_args/` 零 Mathlib。
- 不修改任何编译器前端诊断、项目加载或退出输出流行为。

## 3. 验收清单

- [x] `formal/parser/f6_cli_check_args/F6CliCheckArgs.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CliCheckArgs.lean`（6 条定理：2 `unbounded` + 4 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`classifyCheckArgs_zero`、`classifyCheckArgs_project`、`classifyCheckArgs_source_with_root`、`checkExitCode_injective` 与 `checkExitCode_le_two` 零公理依赖，`classifyCheckArgs_ge_four_rejects` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-cli-kernel` 全量单测、`cargo clippy -p lang-cli-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR 远端主 CI 与 F6 双轨作业验收合入 `main@928cd465` 归档
