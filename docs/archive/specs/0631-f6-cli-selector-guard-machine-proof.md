# SPEC-0631：F6 `lang-cli-kernel/selector_segments_guard` 项目入口选择器点分段非空与全合法校验双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-cli-kernel/selector_segments_guard` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-cli-kernel` 形式化验证（轨道 C 第四十三片） |
| 前置 Spec | [SPEC-0630](0630-f6-cli-physical-root-overlap-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0630](0630-f6-cli-physical-root-overlap-machine-proof.md) 推进轨道 C，将 `crates/lang-cli/src/project_command.rs` 中的纯算法内核抽离至零 LLVM、零外部依赖的 `crates/lang-cli-kernel/src/selector_segments_guard.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 CLI 外部语义或错误处理行为。

### 1.1 Lean 4 定理清单（`formal/parser/f6_cli_selector_guard/F6CliSelectorGuard.lean`）

  - `selector_zero_rejected`
  - `selector_invalid_segment_rejected`
  - `selector_single_valid`
  - `selector_positive_valid`
  - `selector_valid_iff`
  - `selector_nonempty_of_valid`

### 1.2 Kani 有界验证（`crates/lang-cli-kernel/src/selector_segments_guard_kani.rs`）

- `verify_cli_selector_zero_segments_rejected_exhaustive`
- `verify_cli_selector_invalid_segment_rejected_full_usize`
- `verify_cli_selector_valid_iff_full_usize`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明（6 条定理（5 `unbounded` + 1 `complete finite domain`））；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-cli-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_cli_selector_guard/` 零 Mathlib。
- 不修改任何文件系统 I/O、进程拉起或诊断输出文案。

## 3. 验收清单

- [x] `formal/parser/f6_cli_selector_guard/F6CliSelectorGuard.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CliSelectorGuard.lean`（6 条定理（5 `unbounded` + 1 `complete finite domain`），零 `sorry`、零警告）；`#print axioms` 实测：`selector_zero_rejected` 与 `selector_single_valid` 零公理依赖，其余 4 条定理仅依赖 `[propext]`
- [x] `crates/lang-cli-kernel` 全量单测、`cargo clippy -p lang-cli-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #639 远端主 CI 与 F6 双轨作业验收合入 `main@ab09e64a5` 归档
