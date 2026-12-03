# SPEC-0583：F6 轨道 C 首片 `lang-cli-kernel/cli_args` 零 LLVM 子 Crate 拆分与全局选项/退出码双轨证明

> **性质**：交付合同 · **状态**：in-progress · **读取时机**：实施或验收轨道 C（`lang-cli-kernel`）首片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | in-progress |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-cli-kernel` 形式化验证（轨道 C 首片） |
| 前置 Spec | [SPEC-0566](../../archive/specs/0566-f6-declaration-index-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0566](../../archive/specs/0566-f6-declaration-index-machine-proof.md) 确立的零 LLVM 轻量 F6 双轨路线，新增零外部依赖、零 LLVM 依赖且 `#![forbid(unsafe_code)]` 的纯内核子 crate `crates/lang-cli-kernel`（由 `crates/lang-cli` 生产路径直接依赖），彻底解耦 `lang-cli` 纯算法内核与 `inkwell`/LLVM 21.1 编译链路。本片对 `crates/lang-cli/src/main.rs` 的全局 `--message-format` 解析、帮助拼写分类与 I/O 写刷退出码守卫抽离至 `crates/lang-cli-kernel/src/cli_args.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 `kovenc` CLI 参数解析、错误文案或退出码行为。

### 1.1 证明对象与源码对应

- `parse_global_message_format`（`lang-cli-kernel::cli_args` ↔ `lang-cli/src/main.rs`）：
  - **定理 1（`parseGlobalOpt_default_consumes_zero`，`complete finite domain`）**：空参数或非选项首参默认 `Human` 且消费 `0` 个参数。
  - **定理 2（`parseGlobalOpt_malformed_precedence`，`complete finite domain`）**：缺值 `--message-format` 与未知格式优先报错，不受后续参数影响。
  - **定理 3（`parseGlobalOpt_duplicate_rejected`，`complete finite domain`）**：合法首参后重复出现 `--message-format` 恒报 `DuplicateOption`。
  - **定理 4（`parseGlobalOpt_consumed_le_one`，`complete finite domain`）**：任意成功解析消费参数个数不超过 `1`。
- `exit_code_after_io`（`lang-cli-kernel::cli_args` ↔ `write_output`）：
  - **定理 5（`exitCodeAfterIo_io_failure_is_two`，`unbounded`）**：任意写或 flush 失败恒返回退出码 `2`。
  - **定理 6（`exitCodeAfterIo_clean_preserves_status`，`unbounded`）**：写与 flush 均成功时原样保留任意命令状态码。

### 1.2 Kani 有界验证（零 LLVM 子 crate 直接验证）

在 `crates/lang-cli-kernel/src/cli_args_kani.rs` 提供 3 个 harness（`cargo kani -p lang-cli-kernel --lib`）：
- `verify_cli_parse_global_message_format_cases`（`#[kani::unwind(32)]`）
- `verify_cli_exit_code_after_io_full_u8`
- `verify_cli_help_command_classification`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 2 条定理为 `proved (model, unbounded)`、4 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-cli-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_cli_args/` 零 Mathlib。
- 不修改任何 `kovenc` 命令行语义或输出文案。

## 3. 验收清单

- [x] `formal/parser/f6_cli_args/F6CliArgs.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CliArgs.lean`（6 条定理：2 `unbounded` + 4 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`parseGlobalOpt_consumed_le_one` 仅依赖 `[propext]`，其余 5 条定理零公理依赖
- [x] `crates/lang-cli-kernel` 全量单测、`cargo clippy -p lang-cli-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0（`cargo kani -p lang-cli-kernel --lib`）验证通过
- [ ] 接入 `parser-formal-f6.yml`，待 PR 远端主 CI 与 F6 双轨作业实跑验收后归档
