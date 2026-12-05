# SPEC-0586：F6 `lang-cli-kernel/project_manifest` 项目名字符集、Windows 盘符前缀与源码根校验双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 `lang-cli-kernel/project_manifest` 局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-cli-kernel` 形式化验证（轨道 C 第四片） |
| 前置 Spec | [SPEC-0585](0585-f6-cli-run-control-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0585](0585-f6-cli-run-control-machine-proof.md) 推进轨道 C，对 `crates/lang-cli/src/project/manifest.rs` 的项目名字符集规则（ASCII 字母起始 + 字母/数字/`-`/`_` 后续）、Windows 盘符前缀识别（`<ASCII letter>:`）以及源码根路径校验优先级（空串 > 绝对路径/盘符 > 父目录逃逸）抽离至 `crates/lang-cli-kernel/src/project_manifest.rs`，补齐 Lean 4 + Kani 双轨机器证明（新增 6 条 Lean 4 定理 + 3 个 Kani harness）。不改变任何现有 `koven.toml` 清单解析或报错行为。

### 1.1 证明对象与源码对应

- `is_valid_project_name`（`lang-cli-kernel::project_manifest` ↔ `project/manifest.rs`）：
  - **定理 1（`validProjectName_nil`，`unbounded`）**：空项目名恒拒绝。
  - **定理 2（`validProjectName_nonAlpha_rejected`，`unbounded`）**：非 ASCII 字母起首的项目名恒拒绝。
  - **定理 3（`tailValid_iff_no_other`，`unbounded`）**：尾字符序列合法当且仅当不含非法类别字符。
- `validate_source_root`（`lang-cli-kernel::project_manifest` ↔ `project/manifest.rs`）：
  - **定理 4（`validateSourceRoot_empty_precedence`，`unbounded`）**：空字符串优先报 `Empty`，不受绝对路径或逃逸标志影响。
  - **定理 5（`validateSourceRoot_absolute_precedence`，`unbounded`）**：非空且绝对/盘符路径优先报 `Absolute`，优先于父目录逃逸。
  - **定理 6（`validateSourceRoot_ok_iff`，`unbounded`）**：返回 `Ok` 当且仅当非空、非绝对且无父目录逃逸。

### 1.2 Kani 有界验证（零 LLVM 子 crate 直接验证）

在 `crates/lang-cli-kernel/src/project_manifest_kani.rs` 提供 3 个 harness（`cargo kani -p lang-cli-kernel --lib`）：
- `verify_cli_project_name_bytes_len_6`
- `verify_cli_windows_drive_prefix_len_4`
- `verify_cli_validate_source_root_bytes_len_6`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, unbounded)`；Kani 轨为 `validated (bounded Rust)`。
- `crates/lang-cli-kernel` 零第三方 Cargo 依赖、零 LLVM 依赖；Lean 4 工程 `formal/parser/f6_cli_project_manifest/` 零 Mathlib。
- 不修改任何文件系统 I/O、TOML 解析器或清单诊断文案。

## 3. 验收清单

- [x] `formal/parser/f6_cli_project_manifest/F6CliProjectManifest.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6CliProjectManifest.lean`（6 条定理，全部 `unbounded`，零 `sorry`、零警告）；`#print axioms` 实测：`validProjectName_nil`、`validProjectName_nonAlpha_rejected`、`validateSourceRoot_empty_precedence` 与 `validateSourceRoot_absolute_precedence` 零公理依赖，`validateSourceRoot_ok_iff` 仅依赖 `[propext]`，`tailValid_iff_no_other` 仅依赖 `[propext, Quot.sound]`
- [x] `crates/lang-cli-kernel` 全量单测、`cargo clippy -p lang-cli-kernel --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0（`cargo kani -p lang-cli-kernel --lib`）验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR 远端主 CI 与 F6 双轨作业验收合入 `main@928cd465` 归档
