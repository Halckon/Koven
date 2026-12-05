# SPEC-0572：F6 第七十片 `lang-lsp/workspace_manifest` 十六进制解码、TOML 注释裁剪与 URI 字节分类双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第七十片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证 F6 第七十片 |
| 前置 Spec | [SPEC-0571](0571-f6-lsp-signature-help-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0571](0571-f6-lsp-signature-help-machine-proof.md) 推进轨道 B，对 `crates/lang-lsp/src/workspace_manifest.rs` 的十六进制字符解码、TOML 引号/转义感知注释裁剪、`file://` URI 保留字节分类与路径前缀提取提取零堆分配共享纯内核 `crates/lang-lsp/src/workspace_manifest_kernel.rs`，补齐双轨机器证明（累计至 70 片 / 426 条 Lean 4 定理 / 203 个 Kani harness）。不改变任何 `--workspace-manifest` 解析或 URI 编解码行为。

### 1.1 证明对象与源码对应

- `hex_val`（`workspace_manifest_kernel.rs` ↔ `workspace_manifest.rs`）：
  - **定理 1（`hexVal_lt_sixteen`，`unbounded`）**：任意成功解码值严格小于 16。
  - **定理 2（`hexVal_case_insensitive_ascii`，`unbounded`）**：ASCII 小写 `a`..`f` 与大写 `A`..`F` 解码完全一致。
- `strip_toml_comment_len`（`workspace_manifest_kernel.rs` ↔ `strip_toml_comment`）：
  - **定理 3（`stripTomlCommentLen_le_length`，`unbounded`）**：裁剪偏移恒不超过输入字节长度。
  - **定理 4（`stripTomlCommentLen_hash_unquoted_stops_zero`，`unbounded`）**：引号外未转义的首字节 `#` 立即在偏移 0 截断。
  - **定理 5（`stripTomlCommentLen_hash_in_quotes_continues`，`unbounded`）**：引号内未转义的 `#` 不触发注释截断。
- `is_uri_unreserved_byte`：
  - **定理 6（`uriUnreserved_ascii_safe`，`unbounded`）**：所有保留字节均为严格 7-bit ASCII（`< 128`）且排除 `%`（37）与空格（32）。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/workspace_manifest_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_manifest_hex_val_full_u8`
- `verify_lsp_manifest_strip_toml_comment_len_6`（`#[kani::unwind(8)]`）
- `verify_lsp_manifest_uri_unreserved_byte_full_u8`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 6 条定理均为 `proved (model, unbounded)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_workspace_manifest/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何 `project.toml` 发现或 `file://` URI 转换行为。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_workspace_manifest/F6LspWorkspaceManifest.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspWorkspaceManifest.lean`（6 条定理：6 `unbounded`，零 `sorry`、零警告）；`#print axioms` 实测：`stripTomlCommentLen_hash_unquoted_stops_zero` 与 `stripTomlCommentLen_hash_in_quotes_continues` 零公理依赖，`hexVal_lt_sixteen` 与 `stripTomlCommentLen_le_length` 仅依赖 `[propext, Quot.sound]`，`hexVal_case_insensitive_ascii` 与 `uriUnreserved_ascii_safe` 仅依赖 `[propext, Classical.choice, Quot.sound]`
- [x] `crates/lang-lsp/src/workspace_manifest_kernel_tests.rs` 与 `workspace_manifest::tests`、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR 远端主 CI 与 F6 双轨作业验收合入 `main@928cd465` 归档
