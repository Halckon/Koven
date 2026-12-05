# SPEC-0587：F6 `lang-cli-kernel/format_args` 格式化子命令参数分类与 `--check`/输出退出码决策双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-cli-kernel/format_args` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-cli-kernel` 形式化验证（轨道 C 第五片） |
| 前置 Spec | [SPEC-0586](0586-f6-cli-project-manifest-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0586](0586-f6-cli-project-manifest-machine-proof.md) 推进轨道 C，对 `crates/lang-cli/src/format.rs` 的 `kovenc fmt` 参数形态分类（零参报错、单文件路径、两参 `--check <file>` 及拒绝以 `-` 开头选项充当路径或过多参数）与格式化结果/退出码决策抽离至 `crates/lang-cli-kernel/src/format_args.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 `kovenc fmt` 用法提示、格式化逻辑或退出码行为。

### 1.1 证明对象与源码对应

- `classify_format_args`（`lang-cli-kernel::format_args` ↔ `format.rs`）：
  - **定理 1（`classifyFormatArgs_zero`，`complete finite domain`）**：空参数恒报缺失文件参数。
  - **定理 2（`classifyFormatArgs_single_file`，`complete finite domain`）**：单参且非选项形态恒归类为输出模式（`emit`）。
  - **定理 3（`classifyFormatArgs_check_file`，`complete finite domain`）**：两参 `--check <non-option>` 恒归类为检查模式（`check`）。
  - **定理 4（`classifyFormatArgs_ge_three_fails`，`unbounded`）**：参数个数 `≥ 3` 恒报错拒绝。
- `decide_format_outcome` / `format_exit_code`（`lang-cli-kernel::format_args` ↔ `format.rs`）：
  - **定理 5（`decideFormatOutcome_exit_one_iff`，`complete finite domain`）**：返回退出码 `1` 当且仅当处于 `--check` 模式且源码存在格式差异。
  - **定理 6（`decideFormatOutcome_emit_mode`，`unbounded`）**：输出模式下无论是否变更均输出格式化结果且退出码为 `0`。

### 1.2 Kani 有界验证（零 LLVM 子 crate 直接验证）

在 `crates/lang-cli-kernel/src/format_args_kani.rs` 提供 3 个 harness（`cargo kani -p lang-cli-kernel --lib`）：
- `verify_cli_format_args_classification_full_usize`
- `verify_cli_format_outcome_and_exit_code_exhaustive`
- `verify_cli_format_option_path_never_accepted_as_file`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 2 条定理为 `proved (model, unbounded)`、4 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_cli_format_args/` 零 Mathlib。
- 不修改任何源码读取、词法/语法格式化器实现或错误文案。

## 3. 验收清单

- [x] `formal/parser/f6_cli_format_args/F6CliFormatArgs.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CliFormatArgs.lean`（6 条定理：2 `unbounded` + 4 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`classifyFormatArgs_zero`、`classifyFormatArgs_single_file`、`classifyFormatArgs_check_file`、`decideFormatOutcome_exit_one_iff` 与 `decideFormatOutcome_emit_mode` 零公理依赖，`classifyFormatArgs_ge_three_fails` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-cli-kernel` 全量单测、`cargo clippy -p lang-cli-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR 远端主 CI 与 F6 双轨作业验收合入 `main@928cd465` 归档
