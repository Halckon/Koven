# SPEC-0568：F6 第六十六片 `lang-lsp/semantic_tokens` 增量 Delta 编码、差异窗口缩放与符号分类双轨证明

> **性质**：交付合同 · **状态**：done · **读取时机**：实施或验收 F6 第六十六片局部机器证明与双轨 CI 时 · **唯一真源**：本页验收账本

| 字段 | 值 |
|---|---|
| 状态 | done |
| 目标版本 | Guide v0.47 |
| 所属阶段 | Phase 6 / `lang-lsp` 形式化验证 F6 第六十六片 |
| 前置 Spec | [SPEC-0577](0577-f6-lsp-position-adapter-machine-proof.md) |
| 关联设计 | [F6 局部机器证明前置设计](../../proposals/parser-formal-verification/f6-machine-proof-design.md) |
| 关联验证合同 | [Parser 验证与证据合同](../../proposals/parser-formal-verification/contracts/validation.md) |

## 1. Goal

沿 [SPEC-0577](0577-f6-lsp-position-adapter-machine-proof.md) 推进轨道 B，对 `crates/lang-lsp/src/semantic_tokens.rs` 的增量 delta 编码、差异编辑窗口缩放及符号种类分类提取零堆分配共享纯内核 `crates/lang-lsp/src/semantic_tokens_kernel.rs`，补齐双轨机器证明（累计至 66 片 / 402 条 Lean 4 定理 / 191 个 Kani harness）。不改变任何现有 LSP 语义高亮输出。

### 1.1 证明对象与源码对应

- `delta_encode_step`（`semantic_tokens_kernel.rs` ↔ `semantic_tokens.rs`）：
  - **定理 1（`deltaEncodeStep_zero_length_none`，`unbounded`）**：零长度 span 恒被跳过。
  - **定理 2（`deltaEncodeStep_same_line_overlap_none`，`unbounded`）**：同行重叠 span（`col < prev_end`）恒被跳过。
  - **定理 3（`deltaEncodeStep_same_line_exact`，`unbounded`）**：同行非重叠输出 `delta_line = 0`、`delta_start = col - prev_col` 与 `new_end = col + length`。
  - **定理 4（`deltaEncodeStep_new_line_exact`，`unbounded`）**：跨行输出 `delta_line = line - prev_line` 并重置 `delta_start = col`。
- `diff_token_window`（`semantic_tokens_kernel.rs` ↔ `diff_semantic_tokens`）：
  - **定理 5（`diffTokenWindow_bounds_and_scale`，`unbounded`）**：合法公共前缀/后缀长度下的 5-slot `u32` 缩放与插入切片范围 `[prefix, next_len - suffix] ⊆ [0, next_len]`。
- `nominal_kind_token_type` / `local_symbol_token_class`：
  - **定理 6（`nominalKindTokenType_exact`，`complete finite domain`）**：5 种 `NominalKind` 到 `TT_INTERFACE`/`TT_ENUM`/`TT_CLASS` 的精确投影。

### 1.2 Kani 有界验证（直接生产 Rust 共享内核）

在 `crates/lang-lsp/src/semantic_tokens_kernel_kani.rs` 提供 3 个零堆分配 harness：
- `verify_lsp_semantic_delta_encode_step_full_u32`
- `verify_lsp_semantic_diff_token_window_full_usize`
- `verify_lsp_semantic_nominal_and_local_symbol_exhaustive`

## 2. 边界与非目标

- 不宣称取得全输入生产 G4 证明：Lean 4 轨 5 条定理为 `proved (model, unbounded)`、1 条定理为 `proved (model, complete finite domain)`；Kani 轨为 `validated (bounded Rust)`。
- 不引入任何外部 Cargo 依赖；Lean 4 工程 `formal/parser/f6_lsp_semantic_tokens/` 仅依赖 Lean 4 核心库（零 Mathlib）。
- 不修改任何 LSP 语义高亮行为。

## 3. 验收清单

- [x] `formal/parser/f6_lsp_semantic_tokens/F6LspSemanticTokens.lean` 在 Lean 4 `v4.14.0` 下通过 `lake build` 与 `lake env lean -DwarningAsError=true F6LspSemanticTokens.lean`（6 条定理：5 `unbounded` + 1 `complete finite domain`，零 `sorry`、零警告）；`#print axioms` 实测：`deltaEncodeStep_zero_length_none` 与 `deltaEncodeStep_same_line_overlap_none` 仅依赖 `[propext]`，`deltaEncodeStep_same_line_exact`、`deltaEncodeStep_new_line_exact` 与 `diffTokenWindow_bounds_and_scale` 仅依赖 `[propext, Quot.sound]`，`nominalKindTokenType_exact` 零公理依赖
- [x] `crates/lang-lsp/src/semantic_tokens_kernel_tests.rs` 与 `lang-lsp` 全量单测、`cargo clippy -p lang-lsp --all-targets -- -D warnings`、`cargo fmt --check` 及本机 Kani 0.68.0 验证通过
- [x] 已接入 `parser-formal-f6.yml` 并经 PR 远端主 CI 与 F6 双轨作业验收合入 `main@928cd465` 归档
