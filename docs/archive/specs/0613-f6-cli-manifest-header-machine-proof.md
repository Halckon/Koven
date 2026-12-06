# SPEC-0613：F6 `lang-cli-kernel/manifest_header` 项目清单元数据版本与源码根非空优先级校验双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-cli-kernel/manifest_header` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-cli-kernel` 形式化验证（轨道 C 第二十五片） |
| 前置 Spec | [SPEC-0612](0612-f6-cli-resource-intake-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0612](0612-f6-cli-resource-intake-machine-proof.md) 推进轨道 C，将 `crates/lang-cli/src/project/manifest.rs` 中的纯算法内核抽离至零 LLVM、零外部依赖的 `crates/lang-cli-kernel/src/manifest_header.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 CLI 外部语义或错误处理行为。

### 1.1 Lean 4 定理清单（`formal/parser/f6_cli_manifest_header/F6CliManifestHeader.lean`）

  - `manifestHeader_schema_precedence`
  - `manifestHeader_version_ge_two_rejected`
  - `manifestHeader_version_zero_rejected`
  - `manifestHeader_empty_roots_rejected`
  - `manifestHeader_valid_nonzero_roots`
  - `manifestHeader_ok_iff`

### 1.2 Kani 有界验证（`crates/lang-cli-kernel/src/manifest_header_kani.rs`）

- `verify_cli_manifest_header_precedence_full_i64_usize`
- `verify_cli_manifest_header_ok_iff_full_i64_usize`
- `verify_cli_manifest_header_constants`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨为模型级机器证明（6 条定理（全部 `unbounded`））；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-cli-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_cli_manifest_header/` 零 Mathlib。
- 不修改任何文件系统 I/O、进程拉起或诊断输出文案。

## 3. 验收清单

- [x] `formal/parser/f6_cli_manifest_header/F6CliManifestHeader.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CliManifestHeader.lean`（6 条定理（全部 `unbounded`），零 `sorry`、零警告）；`#print axioms` 实测：`manifestHeader_schema_precedence`、`manifestHeader_version_zero_rejected` 与 `manifestHeader_empty_roots_rejected` 零公理依赖，其余 3 条定理仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-cli-kernel` 全量单测、`cargo clippy -p lang-cli-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR #639 远端主 CI 与 F6 双轨作业验收合入 `main@ab09e64a5` 归档
