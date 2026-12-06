# SPEC-0590：F6 `lang-cli-kernel/project_args` 项目构建/运行固定参数分类与清理状态守卫双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-cli-kernel/project_args` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-cli-kernel` 形式化验证（轨道 C 第八片） |
| 前置 Spec | [SPEC-0589](0589-f6-cli-native-args-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0589](0589-f6-cli-native-args-machine-proof.md) 推进轨道 C，对 `crates/lang-cli/src/project_command.rs` 的 `kovenc build --project <manifest> --entry <selector> -o <executable>`（固定 6 参数）、`kovenc run --project <manifest> --entry <selector>`（`--` 之前固定 4 参数）参数形态分类与项目模式清理失败退出码守卫（仅在原退出码为 `0` 时升级为 `1`，绝不掩盖非零退出码）抽离至 `crates/lang-cli-kernel/src/project_args.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有项目命令参数校验或错误输出行为。

### 1.1 证明对象与源码对应

- `classify_project_build_args` / `classify_project_run_args`（`lang-cli-kernel::project_args` ↔ `project_command.rs`）：
  - **定理 1（`classifyProjectBuild_exact_six`，`complete finite domain`）**：合法 6 参数项目构建形态恒接受。
  - **定理 2（`classifyProjectBuild_ge_seven_rejected`，`unbounded`）**：参数个数 `≥ 7` 的项目构建命令恒拒绝。
  - **定理 3（`classifyProjectRun_exact_four`，`complete finite domain`）**：合法 4 参数项目运行形态恒接受。
  - **定理 4（`classifyProjectRun_ge_five_rejected`，`unbounded`）**：参数个数 `≥ 5` 的项目运行命令恒拒绝。
- `status_after_project_cleanup`（`lang-cli-kernel::project_args` ↔ `project_command.rs`）：
  - **定理 5（`projectCleanupStatus_preserves_nonzero`，`unbounded`）**：任意非零退出码不被项目清理失败覆盖。
  - **定理 6（`projectCleanupStatus_zero_failure_is_one`，`complete finite domain`）**：退出码 `0` 遭遇清理失败时升级为 `1`。

### 1.2 Kani 有界验证（零 LLVM 子 crate 直接验证）

在 `crates/lang-cli-kernel/src/project_args_kani.rs` 提供 3 个 harness（`cargo kani -p lang-cli-kernel --lib`）：
- `verify_cli_project_build_args_full_usize`
- `verify_cli_project_run_args_full_usize`
- `verify_cli_project_cleanup_status_full_u8`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 3 条定理为 `proved (model, unbounded)`、3 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_cli_project_args/` 零 Mathlib。
- 不修改任何项目编译、链接或入口选择器词法校验逻辑。

## 3. 验收清单

- [x] `formal/parser/f6_cli_project_args/F6CliProjectArgs.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CliProjectArgs.lean`（6 条定理：3 `unbounded` + 3 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`classifyProjectBuild_exact_six`、`classifyProjectRun_exact_four` 与 `projectCleanupStatus_zero_failure_is_one` 零公理依赖，`classifyProjectBuild_ge_seven_rejected`、`classifyProjectRun_ge_five_rejected` 与 `projectCleanupStatus_preserves_nonzero` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-cli-kernel` 全量单测、`cargo clippy -p lang-cli-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #639 远端主 CI 与 F6 双轨作业验收合入 `main@ab09e64a5` 归档
